//! The host operations a plugin reaches through its bindings: one per API function, each checking
//! its arguments, the world's policy and the rate ceilings before it acts.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_automation::script_spells::{Kind, Pick};
use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::view::Vital;
use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_runtime::frame_hook::{CameraKey, HookFrame, NavKey};
use pyreal_client_runtime::travel::{TravelAllow, TravelTarget};
use pyreal_plugin_api::event;
use pyreal_plugin_api::Game;
use pyreal_plugin_api::{
    ApiVersion, AutoDomain, BotFeature, CallError, HostCalls, HostCapability, Permission, UiNode,
    Value,
};
use pyreal_primitives::{ObjectId, Position};

use crate::gamedata::Picture;
use crate::observe::chat_type;
use crate::scripts::events;
use crate::scripts::rules::{self, Ability, Class};
use crate::scripts::windows;
use crate::slot::{SlotState, Timer, Window};
use crate::HostConfig;

/// What a plugin asked of one of the game's panels: the plugin, whether it is hidden, and where
/// its top left is to be (screen pixels).
pub type RetailPanel = (String, Option<bool>, Option<(i64, i64)>);

/// One panel's request as [`crate::PluginHost::retail_ui`] lists it: the panel's name first.
pub type RetailRequest = (String, String, Option<bool>, Option<(i64, i64)>);

/// The game's own panels a plugin may hide or move (`retail_ui`).
pub const RETAIL_PANELS: &[&str] = &[
    "chat",
    "vitals",
    "side_vitals",
    "toolbar",
    "radar",
    "panels",
    "environment",
    "combat",
    "power_bar",
    "examination",
];

/// The game's own pages a plugin may open or close (`retail_ui.open`), each interface mapping them
/// onto what it has.
pub const RETAIL_PAGES: &[&str] = &[
    "inventory",
    "character",
    "spellbook",
    "effects",
    "map",
    "social",
    "fellowship",
    "quests",
    "character_info",
    "options",
    "help",
];

/// The most local chat lines one plugin may print in one frame.
pub const PRINTS_PER_FRAME: usize = 50;

/// The shortest period of a repeating timer: the 20 Hz tick.
pub const MIN_PERIOD_MS: f64 = 50.0;

/// The most timers one plugin may have at once (a sleeping task holds one).
pub const MAX_TIMERS: usize = 256;

/// The most bytes one store scope may hold, as JSON.
pub const SCOPE_QUOTA: usize = 16 << 20;

/// What a frame's calls produce beyond one plugin's own state.
#[derive(Debug, Default)]
pub struct Shared {
    pub next_timer: i64,
    /// An event answering one of the player's gestures is being delivered: a window the plugin
    /// opens now is the player's.
    pub answering: bool,
    /// The interface's remembered places and sizes for the character in the world (the plugin
    /// bar's place, each window's size and place, and whether it is rolled up), by key;
    /// `layout_dirty` when it is to be saved.
    pub layout: BTreeMap<String, Value>,
    pub layout_dirty: bool,
    /// Local lines to print, in order.
    pub printed: Vec<ChatMessage>,
    /// What the host did with its plugins, kept only when asked ([`crate::PluginHost::keep_notes`]).
    pub notes: Option<Vec<crate::Note>>,
    /// This frame's chat lines to hide, by index.
    pub hidden: Vec<usize>,
    /// Every claimed verb and its plugin, to refuse a second claim.
    pub verbs: BTreeMap<String, String>,
    pub verbs_changed: bool,
    /// Verbs a plugin claimed from a script, each with the script's id, for it to lose.
    pub verbs_taken: Vec<(String, String)>,
    /// The character whose store scope is open.
    pub character: Option<String>,
    /// The world and the account logged in, for the store scopes.
    pub world: Option<String>,
    pub account: Option<String>,
    /// Every plugin's actions.
    pub actions: crate::actions::ActionQueue,
    /// The movement in progress.
    pub nav: crate::nav::Nav,
    /// The session before and around the world.
    pub session: crate::session::Session,
    /// Messages for the other clients, sent at the end of the frame.
    pub peers_out: Vec<crate::peers::PeerMessage>,
    /// The camera controls the plugins pressed and let go of this frame, in order.
    pub camera_out: Vec<(CameraKey, bool)>,
    /// The camera controls each plugin holds, by its id: let go of when it stops.
    pub camera_held: BTreeMap<String, BTreeSet<CameraKey>>,
    /// The floor under the world's ambient light, `0xRRGGBB`, and the plugin that set it last:
    /// taken away when it stops.
    pub light_floor: Option<(String, u32)>,
    /// The client's own floor under it, `0xRRGGBB` (RynthVision's dungeon light); 0 for none.
    pub own_light: u32,
    /// The sounds the plugins asked to play this frame, in order.
    pub sounds_out: Vec<pyreal_client_runtime::frame_hook::HookSound>,
    /// The game's sounds the plugins have played, decoded, by id.
    pub game_sounds: BTreeMap<u32, std::sync::Arc<pyreal_audio::wave::Sample>>,
    /// Requests to start at the end of the frame.
    pub net_out: Vec<(i64, crate::net::HttpRequest)>,
    /// Requests outstanding: the asking plugin, and whether the answer is an image.
    pub net_pending: BTreeMap<i64, (String, bool)>,
    pub next_marker: i64,
    pub next_image: i64,
    /// Lines to send, for this frame's interaction step.
    pub chat_out: Vec<String>,
    /// Tells to send by object, for this frame's interaction step.
    pub tells_out: Vec<(ObjectId, String)>,
    /// An attack to stop, for this frame's interaction step.
    pub abort_attack: bool,
    /// An attack to stop if the client is still attacking: an unloaded or suspended plugin's.
    pub abort_attack_if_attacking: bool,
    /// When each object's last appraisal arrived, on the frame clock, with its delivery number;
    /// and the appraisal count last looked at.
    pub appraised_at: BTreeMap<u32, (u64, f64)>,
    pub appraisals_seen: u64,
    /// The toasts showing: the plugin's name, the text, and when it goes (frame clock).
    pub toasts: Vec<(String, String, f64)>,
    pub toasts_changed: bool,
    /// The files plugins asked the player for this frame.
    pub import_requests: Vec<crate::import::Request>,
    /// What plugins asked of the game's own panels: panel to (plugin, hidden, place).
    pub retail_ui: BTreeMap<String, RetailPanel>,
    /// The game's pages the interface has, and whether each is open, as the host last said.
    pub retail_pages: BTreeMap<String, bool>,
    /// Pages plugins asked to open (true) or close since the host last took them, in order.
    pub page_requests: Vec<(String, bool)>,
    /// The game object the player carries on the pointer, as the host last said.
    pub dragging: Option<u32>,
    /// Objects plugins put on the pointer since the host last took them, by plugin.
    pub drag_requests: Vec<(String, u32)>,
    /// The plugin that started each drag in progress, by object.
    pub dragged_by: BTreeMap<u32, String>,
    /// Service calls made this frame, delivered at the next.
    pub service_calls: Vec<crate::services::ServiceCall>,
    /// Where the player's input goes among the plugins' windows of their own drawing.
    pub immediate: pyreal_plugin_immediate::Router,
    /// The area those windows are drawn in, in logical pixels.
    pub immediate_area: (f32, f32),
    /// Whether a script's window can go in a window of its own here, and the one the pointer is in.
    pub popouts: bool,
    pub pointer_in: Option<windows::HudOf>,
    /// Text plugins copied, for the clipboard, the last last.
    pub copied: Vec<String>,
    /// Calls delivered and not yet answered, by id.
    pub service_pending: BTreeMap<i64, crate::services::Pending>,
    /// Every running, active plugin's services as they stood at the frame's start: provider,
    /// service and the callers it allows.
    pub service_index: Vec<(String, String, Option<std::collections::BTreeSet<String>>)>,
    /// The places a plugin searches (`nav.search`), indexed as the client's stores change.
    pub(crate) index: crate::search::PlaceIndex,
    /// The player's items as `inventory.items` answers them, kept for the rest of the frame: the
    /// game holds still while the host steps, and a macro's entries ask again and again.
    pub held_items: Option<Value>,
    /// The automation engine for the character in the world, opened at login.
    pub automation: Option<crate::automation::Native>,
    /// The status board: what each plugin publishes, and who subscribes to whom.
    pub status: crate::status::Board,
    /// When each held contract's record arrived on the game's clock, for `quests`.
    pub quests: crate::quests::Anchors,
    /// The server's quest flags and the request for them out, for `quests.flags`.
    pub quest_flags: crate::quest_flags::Reader,
    /// The player's keys as the plugins reach them, for `bindings`.
    pub bindings: crate::bindings::Bindings,
}

/// The most toasts one plugin shows at once, and the longest a toast shows, in seconds.
pub const TOASTS_PER_PLUGIN: usize = 3;
pub const TOAST_MAX_SECS: f64 = 30.0;

/// The client's own commands that open a file the line names: never a plugin's line.
const FILE_VERBS: [&str; 4] = ["log", "loadfile", "loadui", "saveui"];

/// The bots' command words (VTank, RynthAi, Mag-Tools, UtilityBelt, RynthSort,
/// RynthOracle, RynthVision): never sent to the world, and
/// kept for the client's automation (no plugin claims one).
pub const BOT_VERBS: [&str; 7] = ["vt", "ra", "mt", "ub", "rsort", "ro", "rv"];

/// What a line a plugin sends asks of the game, by the client command it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SentJob {
    /// Speech, a tell, a channel, an emote, a server command or another client command.
    Open,
    /// A job of an automation domain, which the world's policy decides.
    Domain(AutoDomain),
    /// A death or a change of player-killer status: only after the player's gesture.
    Gesture,
    /// Who may enter or use the house or loot the player's corpse, or giving the house up: only
    /// after the player's gesture, but from the client's own meta runner, whose metas send these
    /// unasked as RynthAi's do.
    Access,
}

/// The job of a line whose client verb is `verb`, `args` after it, as `table` reads it.
fn sent_job(table: &CommandInterp, verb: &str, args: &str) -> SentJob {
    use pyreal_client_model::cmd::CommandHandler as H;
    let Some(handler) = table.lookup(verb).and_then(|e| e.handler) else {
        return SentJob::Open;
    };
    let words = pyreal_client_model::cmd::interp::find_all_words(args);
    let sub = words.first().map_or("", String::as_str);
    let sub_is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(sub));
    match handler {
        H::Die | H::Sepaku | H::Pklite => SentJob::Gesture,
        H::Lifestone
        | H::Marketplace
        | H::HouseRecall
        | H::MansionRecall
        | H::Pkarena
        | H::Pklarena
        | H::AllegianceHometown => SentJob::Domain(AutoDomain::Nav),
        H::House if sub_is(&["recall", "re", "mansion_recall", "alleg_recall", "ma"]) => {
            SentJob::Domain(AutoDomain::Nav)
        }
        H::House if changes_house(&words) => SentJob::Access,
        H::Permit if sub_is(&["add", "remove"]) => SentJob::Access,
        H::Allegiance | H::Squelch | H::Unsquelch | H::FriendsAdd | H::FriendsRemove => {
            SentJob::Domain(AutoDomain::Social)
        }
        H::Friends if sub_is(&["add", "remove"]) => SentJob::Domain(AutoDomain::Social),
        _ => SentJob::Open,
    }
}

/// Whether the words after `/house` change who may enter or use the house, or give it up.
fn changes_house(words: &[String]) -> bool {
    let is = |i: usize, names: &[&str]| {
        words
            .get(i)
            .is_some_and(|w| names.iter().any(|n| n.eq_ignore_ascii_case(w)))
    };
    is(
        0,
        &[
            "open",
            "close",
            "boot",
            "remove",
            "boot_all",
            "remove_all",
            "abandon",
        ],
    ) || is(0, &["guest", "storage"])
        && is(
            1,
            &[
                "add",
                "remove",
                "remove_all",
                "add_allegiance",
                "remove_allegiance",
            ],
        )
}

impl Shared {
    /// Tell the player `text` in the host's own words: a line in the chat, and a note of it.
    pub fn tell(&mut self, text: &str) {
        self.note(crate::Note::Told(text.to_owned()));
        self.printed.push(crate::host_line(text));
    }

    /// Keep `note`, where notes are kept.
    pub fn note(&mut self, note: crate::Note) {
        if let Some(notes) = self.notes.as_mut() {
            notes.push(note);
        }
    }

    /// The store scopes open now: everywhere, then the world and the character once logged in.
    #[must_use]
    pub fn scope_keys(&self) -> Vec<String> {
        let mut keys = vec!["global".to_owned()];
        if let Some(w) = &self.world {
            keys.push(format!("world:{w}"));
            if let Some(c) = &self.character {
                let account = self.account.as_deref().unwrap_or("");
                keys.push(format!("character:{w}:{account}:{c}"));
            }
        }
        keys
    }
}

/// One plugin's entry into its VM: the host lends this as the plugin's [`HostCalls`].
#[derive(Debug)]
pub struct Call<'a, 'f> {
    pub slot: &'a mut SlotState,
    pub frame: Option<&'a HookFrame<'f>>,
    pub shared: &'a mut Shared,
    pub config: &'a HostConfig,
    pub prints: usize,
    /// The number of this frame's chat lines, for `chat.hide`.
    pub chat_lines: usize,
    /// The plugins' data folders.
    pub files: &'a mut dyn crate::storage::PluginFiles,
    /// The game's data files.
    pub data: &'a dyn crate::gamedata::PluginGameData,
}

/// The farthest from its target a route may end that `nav.path`'s `near` asks for, metres.
pub const MAX_NEAR: f64 = 50.0;

/// How many entries `nav.known_places` and `nav.known_portals` answer an ask that narrows nothing
/// unless its `limit` says: a page of the world's thousands, the nearest first.
pub const LIST_PAGE: usize = 100;

/// The most entries `nav.known_places` and `nav.known_portals` answer at once: a `limit` past it
/// answers this many.
pub const LIST_MOST: usize = 250;

/// The most text a plugin copies to the clipboard at once.
pub const COPY_MAX: usize = 1 << 20;

/// The most bytes one data file a plugin saves may hold, the most files its data folder may, and
/// the most bytes those files may take together, the player's own files in it counted.
pub const DATA_FILE_MAX: usize = 4 << 20;
pub const DATA_FILES_MAX: usize = 1000;
pub const DATA_FOLDER_MAX: u64 = 256 << 20;

/// The most commands one plugin may have, and the most characters of one's help kept.
pub const COMMANDS_MAX: usize = 64;
pub const HELP_CHARS: usize = 1024;

/// What a journey's `opts` allow it, and whether the host draws it. Each kind of leg is an action
/// of its own domain: a portal used, a recall item used and a recall by command are travel
/// (`nav`); a recall cast is a spell on oneself (`buff`, `may_buff`). A drop off a ledge is taken
/// only where the character lands unhurt, unless `max_fall_health_share` (0 to 1) lets the
/// journey's drops cost, together, up to that share of the character's health now.
fn journey_allow(opts: &Value, may_buff: bool) -> Result<(TravelAllow, bool), CallError> {
    let flag = |k: &str| match opts.get(k) {
        Value::Nil => Ok(true),
        v => v
            .as_bool()
            .ok_or_else(|| bad(format!("a journey's {k} is true or false"))),
    };
    let (portals, recalls, show) = (flag("portals")?, flag("recalls")?, flag("show")?);
    let allow = TravelAllow {
        portals,
        spells: recalls && may_buff,
        items: recalls,
        commands: recalls,
        drops: true,
        fall_share: match opts.get("max_fall_health_share") {
            Value::Nil => 0.0,
            v => {
                #[allow(clippy::cast_possible_truncation)]
                let share = v
                    .as_f64()
                    .filter(|s| (0.0..=1.0).contains(s))
                    .ok_or_else(|| bad("a journey's max_fall_health_share is from 0 to 1"))?
                    as f32;
                share
            }
        },
        ends_when_stuck: false,
        cross_traps: true,
        remembers_creatures: true,
    };
    Ok((allow, show))
}

/// Whether a plugin may write `path` in its data folder.
fn check_data_path(path: &str) -> Result<(), CallError> {
    if !pyreal_plugin_api::manifest::is_package_path(path) {
        return Err(bad(format!(
            "{path:?} is not a path inside the data folder"
        )));
    }
    // Windows opens a device, not a file, under these names in any folder.
    if path
        .split('/')
        .any(crate::automation::dun_routes::reserved_on_windows)
        || path.contains(char::is_control)
    {
        return Err(bad(format!(
            "{path:?} is not a valid filename on all supported platforms"
        )));
    }
    if path.split('/').any(crate::storage::runs_when_opened) {
        return Err(bad(format!(
            "{path:?} is a type of file that can run when it is opened"
        )));
    }
    // The folder's list leaves dot files out, so they would escape its cap.
    if path.split('/').any(|c| c.starts_with('.')) {
        return Err(bad(format!("{path:?} starts with a dot")));
    }
    Ok(())
}

fn bad(msg: impl Into<String>) -> CallError {
    CallError::BadArgs(msg.into())
}

fn arg_str<'v>(args: &'v [Value], i: usize, what: &str) -> Result<&'v str, CallError> {
    args.get(i)
        .and_then(Value::as_str)
        .ok_or_else(|| bad(format!("{what} must be a string")))
}

/// A duration given in milliseconds, as seconds within `min`..=`max` seconds.
fn millis(v: &Value, min: f64, max: f64, what: &str) -> Result<f64, CallError> {
    v.as_f64()
        .filter(|ms| ms.is_finite() && *ms / 1000.0 >= min && *ms / 1000.0 <= max)
        .map(|ms| ms / 1000.0)
        .ok_or_else(|| {
            bad(format!(
                "{what} is from {} to {} milliseconds",
                min * 1000.0,
                max * 1000.0
            ))
        })
}

/// The verb and the words `automation.command` is asked with.
fn command_words(args: &[Value]) -> Result<(String, Vec<String>), CallError> {
    let verb = arg_str(args, 0, "the verb")?.to_ascii_lowercase();
    let words = match args.get(1) {
        Some(Value::List(l)) => l
            .iter()
            .map(|w| {
                w.as_str()
                    .map_or_else(|| value_text(Some(w)), str::to_owned)
            })
            .collect(),
        Some(v) => v
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    };
    Ok((verb, words))
}

/// The movement control a held motion names.
fn motion_key(v: &Value) -> Result<NavKey, CallError> {
    match v.as_str() {
        Some("forward") => Ok(NavKey::Forward),
        Some("backward") => Ok(NavKey::Backward),
        Some("strafe_left") => Ok(NavKey::StrafeLeft),
        Some("strafe_right") => Ok(NavKey::StrafeRight),
        Some("turn_left") => Ok(NavKey::TurnLeft),
        Some("turn_right") => Ok(NavKey::TurnRight),
        _ => Err(bad(
            "a motion is forward, backward, strafe_left, strafe_right, turn_left or turn_right",
        )),
    }
}

/// The controls a motion or a jump's direction names: one, by `one`, or two, a list of a forward or
/// backward control and a strafe, held together (a diagonal). The forward or backward one first.
fn paired_keys(
    v: &Value,
    one: impl Fn(&Value) -> Result<NavKey, CallError>,
    what: &str,
) -> Result<(NavKey, Option<NavKey>), CallError> {
    let Some(list) = v.as_list() else {
        return Ok((one(v)?, None));
    };
    let along = |k: NavKey| matches!(k, NavKey::Forward | NavKey::Backward);
    let side = |k: NavKey| matches!(k, NavKey::StrafeLeft | NavKey::StrafeRight);
    match list {
        [k] => Ok((one(k)?, None)),
        [a, b] => match (one(a)?, one(b)?) {
            (a, b) if along(a) && side(b) => Ok((a, Some(b))),
            (a, b) if side(a) && along(b) => Ok((b, Some(a))),
            _ => Err(bad(format!(
                "{what} names two controls only as forward or backward and a strafe"
            ))),
        },
        _ => Err(bad(format!("{what} names one control, or two"))),
    }
}

/// A flag that may be left out (false).
fn flag(v: &Value, what: &str) -> Result<bool, CallError> {
    match v {
        Value::Nil => Ok(false),
        v => v
            .as_bool()
            .ok_or_else(|| bad(format!("{what} is true or false"))),
    }
}

/// Argument `i` as a whole number from 0 to `u32::MAX`.
fn arg_u32(args: &[Value], i: usize, what: &str) -> Result<u32, CallError> {
    args.get(i)
        .and_then(Value::as_i64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| bad(format!("{what} is a whole number of 0 or more")))
}

fn arg_id(args: &[Value], i: usize) -> Result<ObjectId, CallError> {
    args.get(i)
        .and_then(Value::as_i64)
        .and_then(|v| u32::try_from(v).ok())
        .map(ObjectId)
        .ok_or_else(|| bad("an object id must be a whole number"))
}

impl Call<'_, '_> {
    pub(crate) fn frame(&self, op: &str) -> Result<&HookFrame<'_>, CallError> {
        self.frame.ok_or_else(|| {
            CallError::Failed(format!(
                "{op} is unavailable while the plugin loads outside the game"
            ))
        })
    }

    pub(crate) fn now(&self) -> f64 {
        self.frame.map_or(0.0, |f| f.local_time)
    }

    fn player_get(&self, key: &str) -> Result<Value, CallError> {
        let f = self.frame("game.player")?;
        let view = f.view;
        let Some(id) = view.player() else {
            return Ok(Value::Nil);
        };
        let vital = |v: Vital| {
            view.vital(id, v).map_or(Value::Nil, |(cur, max)| {
                Value::map().with("current", cur).with("max", max)
            })
        };
        Ok(match key {
            "id" => Value::from(id.0),
            "name" => Value::from(view.character_name().map(str::to_owned)),
            "level" => f
                .world
                .player_qualities()
                .map_or(Value::Nil, |q| Value::from(q.inq_int(25))),
            "health" => vital(Vital::Health),
            "stamina" => vital(Vital::Stamina),
            "mana" => vital(Vital::Mana),
            "xp" => {
                crate::observe::experience(f.world).map_or(Value::Nil, |(total, unassigned)| {
                    Value::map()
                        .with("total", total)
                        .with("unassigned", unassigned)
                        .with(
                            "to_level",
                            crate::observe::experience_to_level(f.world, view),
                        )
                })
            }
            "luminance" => {
                let (earned, max) = view.luminance();
                Value::map().with("earned", earned).with("max", max)
            }
            "burden" => Value::from(view.load()),
            "coords" => view
                .player_coords()
                .map_or(Value::Nil, |(x, y)| Value::map().with("x", x).with("y", y)),
            "heading" => f
                .places
                .player()
                .map_or(Value::from(view.player_heading()), |p| {
                    Value::from((crate::places::heading(&p) * 10.0).round() / 10.0)
                }),
            "position" => f
                .places
                .player()
                .map_or(Value::Nil, |p| crate::places::to_value(&p)),
            "autorun" => Value::from(f.places.autorun()),
            "outside" => Value::from(view.player_outside()),
            "combat_mode" => Value::from(view.combat_mode()),
            "vitae" => Value::from(view.vitae()),
            "skills" => Value::List(
                view.skills()
                    .iter()
                    .map(|s| {
                        Value::map()
                            .with("id", s.id)
                            .with("name", s.name.as_str())
                            .with(
                                "training",
                                match s.sac {
                                    2 => "trained",
                                    3 => "specialized",
                                    _ => "untrained",
                                },
                            )
                            .with("base", s.level)
                            .with("current", s.effective)
                    })
                    .collect(),
            ),
            "enchantments" => Value::List(
                view.active_effects()
                    .into_iter()
                    .map(|e| {
                        Value::map()
                            .with("spell", e.spell)
                            .with("caster", e.caster.map(|id| id.0))
                            .with("name", e.name.as_str())
                            .with("beneficial", e.beneficial)
                            .with("remaining", (!e.permanent).then_some(e.remaining))
                            .with("category", view.spell_category(e.spell))
                    })
                    .collect(),
            ),
            other => crate::character::field(f, other).unwrap_or_default(),
        })
    }

    fn object_get(&self, id: ObjectId, key: &str) -> Result<Value, CallError> {
        let f = self.frame("an object handle")?;
        let Some(w) = f.world.weenie(id) else {
            return Ok(Value::Nil);
        };
        let d = &w.pwd;
        Ok(match key {
            "id" => Value::from(id.0),
            "name" => Value::from(d.name.as_str()),
            "icon" => Value::from(d.icon_id),
            "type" => Value::from(d.obj_type),
            "wcid" => Value::from(d.wcid),
            "container" => Value::from(crate::reads::holder(d.container_id).map(|c| c.0)),
            "wielder" => Value::from(crate::reads::holder(d.wielder_id).map(|c| c.0)),
            "stack" => Value::from(d.stack_size.map(u32::from)),
            "value" => Value::from(d.value),
            "burden" => Value::from(d.burden.map(u32::from)),
            "selected" => Value::from(w.selected),
            "position" => f
                .places
                .object(id)
                .map_or(Value::Nil, |p| crate::places::to_value(&p)),
            "class" => Value::from(crate::reads::class_of(w).1),
            "class_id" => Value::from(crate::reads::class_of(w).0),
            "uses" => Value::from(d.structure.map(u32::from)),
            "max_uses" => Value::from(d.max_structure.map(u32::from)),
            // A zero timer can still be held until the server clears the
            // group, just as on the inventory icon.
            "cooldown" => Value::from(
                d.cooldown_id
                    .filter(|&id| (1..0x8000).contains(&id))
                    .and_then(|id| f.view.cooldown_held(id, f.view.now()))
                    .map(|seconds| seconds.max(0.0)),
            ),
            "max_stack" => Value::from(d.max_stack_size.map(u32::from)),
            "slot" => Value::from(crate::reads::slot(d.location)),
            "material" => Value::from(d.material_type),
            "workmanship" => Value::from(d.workmanship.map(f64::from)),
            "plural" => Value::from(d.plural_name.clone()),
            "monarch" => Value::from(d.monarch.map(|c| c.0)),
            "spells" => Value::List(
                crate::reads::spells(f.world, id)
                    .into_iter()
                    .map(Value::from)
                    .collect(),
            ),
            "armor_levels" => f
                .world
                .appraisal
                .get(id)
                .filter(|p| p.success_flag != 0)
                .and_then(|p| p.base_armor)
                .map_or(Value::Nil, |levels| {
                    Value::List(
                        levels
                            .into_iter()
                            .map(|level| Value::from(level.cast_signed()))
                            .collect(),
                    )
                }),
            "appraised" => Value::from(f.world.appraisal.get(id).is_some()),
            "appraised_at" => Value::from(
                self.shared
                    .appraised_at
                    .get(&id.0)
                    .map(|(_, t)| *t - self.slot.loaded_at),
            ),
            "open" => Value::from(crate::reads::open(f, id)),
            "target_type" => Value::from(d.target_type),
            "radar_color" => Value::from(d.blip_color.map(u32::from)),
            "radar_behavior" => Value::from(d.radar_enum.map(u32::from)),
            "physics_state" => Value::from(f.world.physics(id).map(|p| p.state)),
            _ => Value::Nil,
        })
    }

    fn world_find(&self, filter: &Value) -> Result<Value, CallError> {
        let f = self.frame("game.world:find")?;
        let name = filter.get("name").as_str();
        let contains = filter.get("name_contains").as_str().map(str::to_lowercase);
        let container = filter.get("container").as_i64();
        let kind = filter.get("type").as_i64();
        let wcid = filter.get("wcid").as_i64();
        let wielder = filter.get("wielder").as_i64();
        let class = filter.get("class");
        let conditions = crate::reads::Condition::list(filter.get("where")).map_err(bad)?;
        let limit = match filter.get("limit") {
            Value::Nil => None,
            v => Some(
                v.as_i64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| bad("limit is a whole number"))?,
            ),
        };
        let nearest_first = match filter.get("sort") {
            Value::Nil => false,
            v if v.as_str() == Some("distance") => true,
            _ => {
                return Err(bad(
                    "sort is \"distance\" (nearest first), or absent (id order)",
                ))
            }
        };
        let within = match filter.get("within") {
            Value::Nil => None,
            v => Some(
                v.as_f64()
                    .filter(|d| d.is_finite() && *d >= 0.0)
                    .ok_or_else(|| bad("within is a number of meters"))?,
            ),
        };
        let monster = filter.get("monster").as_bool();
        let inventory = match filter.get("inventory") {
            Value::Nil => None,
            flag => Some(
                flag.as_bool()
                    .ok_or_else(|| bad("inventory must be true or false"))?,
            ),
        };
        for k in filter.as_map().into_iter().flatten().map(|(k, _)| k) {
            if ![
                "name",
                "name_contains",
                "container",
                "type",
                "within",
                "monster",
                "wcid",
                "wielder",
                "inventory",
                "class",
                "where",
                "limit",
                "sort",
            ]
            .contains(&k.as_str())
            {
                return Err(bad(format!("game.world:find has no filter {k:?}")));
            }
        }
        let me = f.places.player();
        let player = f.world.player;
        // A world that asks for parity: only what the radar shows, and what the player holds.
        let held = if inventory.is_some() || self.config.policy.read_parity {
            crate::observe::held_items(f)
        } else {
            Default::default()
        };
        let parity: Option<std::collections::BTreeSet<ObjectId>> =
            self.config.policy.read_parity.then(|| {
                f.view
                    .radar_objects()
                    .iter()
                    .map(|r| r.id)
                    .chain(held.keys().copied().map(ObjectId))
                    .collect()
            });
        let mut ids: Vec<u32> = f
            .world
            .tables
            .weenies
            .iter()
            .filter(|(id, _)| inventory.is_none_or(|wanted| held.contains_key(&id.0) == wanted))
            .filter(|(_, w)| {
                let d = &w.pwd;
                name.is_none_or(|n| d.name == n)
                    && contains
                        .as_deref()
                        .is_none_or(|c| d.name.to_lowercase().contains(c))
                    && container.is_none_or(|c| {
                        crate::reads::holder(d.container_id).map(|x| i64::from(x.0)) == Some(c)
                    })
                    && kind.is_none_or(|t| i64::from(d.obj_type) == t)
                    && wcid.is_none_or(|c| i64::from(d.wcid) == c)
                    && wielder.is_none_or(|c| {
                        crate::reads::holder(d.wielder_id).map(|x| i64::from(x.0)) == Some(c)
                    })
                    && match class {
                        Value::Nil => true,
                        Value::Str(s) => crate::reads::class_of(w).1.eq_ignore_ascii_case(s),
                        c => c.as_i64() == Some(i64::from(crate::reads::class_of(w).0)),
                    }
                    && monster.is_none_or(|m| {
                        // A creature the character can attack that is not a player: not the
                        // town's people.
                        use pyreal_rules::weenie::bitfield;
                        let is = d.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0
                            && d.bitfield & bitfield::PLAYER == 0
                            && d.bitfield & bitfield::ATTACKABLE != 0;
                        is == m
                    })
            })
            .filter(|(k, _)| Some(*k) != player || monster.is_none())
            // What is out of the world is not drawn, and is not found until it stands in it again.
            .filter(|(k, _)| !f.places.out_of_world(*k))
            .filter(|(k, _)| parity.as_ref().is_none_or(|p| p.contains(k)))
            .filter(|(k, _)| {
                within.is_none_or(|r| {
                    me.zip(f.places.object(*k))
                        .is_some_and(|(a, b)| crate::places::distance(&a, &b) <= r)
                })
            })
            .filter(|(k, _)| conditions.iter().all(|c| c.holds(f.world, *k)))
            .map(|(k, _)| k.0)
            .collect();
        ids.sort_unstable();
        if nearest_first {
            let away = |id: u32| {
                me.zip(f.places.object(ObjectId(id)))
                    .map_or(f64::INFINITY, |(a, b)| crate::places::distance(&a, &b))
            };
            ids.sort_by(|a, b| away(*a).total_cmp(&away(*b)).then(a.cmp(b)));
        }
        if let Some(n) = limit {
            ids.truncate(n);
        }
        Ok(Value::List(ids.into_iter().map(Value::from).collect()))
    }

    fn store_scope(&self, args: &[Value]) -> Result<String, CallError> {
        let keys = self.shared.scope_keys();
        let find = |prefix: &str| keys.iter().find(|k| k.starts_with(prefix)).cloned();
        match arg_str(args, 0, "the store scope")? {
            "global" => Ok("global".to_owned()),
            "world" => find("world:").ok_or_else(|| {
                CallError::Failed("store.world is available once a character is logged in".into())
            }),
            "character" => find("character:").ok_or_else(|| {
                CallError::Failed(
                    "store.character is available once a character is logged in".into(),
                )
            }),
            other => Err(bad(format!(
                "store.{other} is not in this version of the API"
            ))),
        }
    }

    /// Whether the world stops automation now because the character is a player killer (its
    /// policy's `pk_automation = false`).
    fn pk_blocked(&self) -> bool {
        !self.config.policy.pk_automation
            && self
                .frame
                .is_some_and(|f| f.view.pk_status() != pyreal_client_contract::view::PkStatus::Npk)
    }

    /// Whether the world allows an action in `domain` now, with or without a gesture behind it.
    fn world_allows(&self, domain: AutoDomain) -> bool {
        let interactive = self.slot.activation_until >= self.now();
        self.config.policy.allows(domain, interactive) && (interactive || !self.pk_blocked())
    }

    /// Whether an action in `domain` may run now: `Ok(None)` to go ahead, or `Ok(Some(id))` when
    /// the world forbids it (the id of its promise, settled failed at the next frame).
    fn gate(&mut self, name: &'static str, domain: AutoDomain) -> Result<Option<i64>, CallError> {
        // An activity this plugin runs through the lease is gated as the native one would be.
        let me = self.slot.manifest.id.to_string();
        let leased = self
            .shared
            .automation
            .as_ref()
            .and_then(|n| n.engine.lease_gate(&n.world, &me, domain));
        if self.world_allows(domain) && leased.is_none() {
            Ok(self.yield_to_automation(name, domain, true))
        } else {
            let me = self.slot.manifest.id.to_string();
            Ok(Some(self.shared.actions.refuse(
                &me,
                name,
                "denied_by_world",
            )))
        }
    }

    /// An action no gesture asked for in `domain`, while the client's own automation works in it
    /// or holds it: refused (`automation_running`, `automation_paused`, `player_moving`; see
    /// [`pyreal_automation::Automation::plugin_wait`]). A movement is refused too while the
    /// client's automation moves the character. The client's own meta runner is part of it.
    fn yield_to_automation(
        &mut self,
        name: &'static str,
        domain: AutoDomain,
        yields: bool,
    ) -> Option<i64> {
        if self.slot.activation_until >= self.now() || self.slot.is_runner() {
            return None;
        }
        let me = self.slot.manifest.id.to_string();
        let native_moves =
            domain == AutoDomain::Nav && self.shared.nav.owner() == Some(crate::automation::NATIVE);
        let why = self
            .shared
            .automation
            .as_ref()
            .and_then(|n| n.engine.plugin_wait(&me, domain, yields))
            .or(native_moves.then_some("automation_running"))?;
        Some(self.shared.actions.refuse(&me, name, why))
    }

    /// A movement no gesture asked for, just after the player moved the character themselves:
    /// refused (`player_moving`), since the player's own movement comes first. Any movement
    /// while the player's own trip is under way: refused (`travelling`).
    fn yield_to_player(&mut self, name: &'static str) -> Option<i64> {
        let now = self.now();
        if self.shared.nav.trip_under_way() {
            let me = self.slot.manifest.id.to_string();
            return Some(self.shared.actions.refuse(&me, name, "travelling"));
        }
        let interactive = self.slot.activation_until >= now;
        (!interactive && self.shared.nav.player_recently_moved(now)).then(|| {
            let me = self.slot.manifest.id.to_string();
            self.shared.actions.refuse(&me, name, "player_moving")
        })
    }

    /// The control lease and the native features' published state (`automation.*`).
    fn automation(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        let feature = |i: usize, args: &[Value]| -> Result<BotFeature, CallError> {
            let key = arg_str(args, i, "the activity")?;
            BotFeature::parse(key)
                .ok_or_else(|| bad(format!("there is no automation feature {key:?}")))
        };
        let me = self.slot.manifest.id.to_string();
        let name = self.slot.manifest.name.clone();
        let answer = |r: Result<(), String>| match r {
            Ok(()) => Value::map().with("ok", true),
            Err(why) => Value::map().with("ok", false).with("why", why.as_str()),
        };
        let permitted = feature_permitted;
        let no_engine = || answer(Err("No character is in the world.".to_owned()));
        match op {
            // A bot's command word a meta's line (or a plugin) asks: `automation.command(verb,
            // words)` answers { ok, said } or { ok = false, why }.
            "automation.command" => {
                let (verb, words) = command_words(args)?;
                let resumed = args.get(2).and_then(Value::as_bool).unwrap_or(false);
                self.automation_word(&verb, &words, resumed)
            }
            // A meta's NeedToBuff.
            "automation.need_to_buff" => Ok(Value::Bool(
                self.shared
                    .automation
                    .as_ref()
                    .is_some_and(crate::automation::Native::need_to_buff),
            )),
            // The priority Auto-Combat's monster rules give an object (nil: none in the world).
            "automation.priority" => {
                let id = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| bad("automation.priority takes an object's id"))?;
                let f = self.frame(op)?;
                let Some(w) = f.world.weenie(ObjectId(id)) else {
                    return Ok(Value::Nil);
                };
                let m = pyreal_automation::Monster {
                    id,
                    name: w.pwd.name.clone(),
                    distance: 0.0,
                    health: None,
                    max_health: None,
                    place: None,
                    wcid: Some(w.pwd.wcid),
                    species: None,
                    in_sight: None,
                    lob: None,
                };
                Ok(self.shared.automation.as_ref().map_or(Value::Nil, |n| {
                    Value::from(i64::from(n.monster_priority(&m)))
                }))
            }
            // What came of a line the player typed (the runner's alone).
            "automation.metas_tell" => {
                if !self.slot.is_runner() {
                    return Err(CallError::Unknown(op.to_owned()));
                }
                let text: String = arg_str(args, 0, "the line")?.chars().take(300).collect();
                if let Some(n) = self.shared.automation.as_mut() {
                    n.world.told.push(text);
                }
                Ok(Value::Nil)
            }
            // A line for the automation log, of the meta's (the runner's alone).
            "automation.metas_note" => {
                if !self.slot.is_runner() {
                    return Err(CallError::Unknown(op.to_owned()));
                }
                let text: String = arg_str(args, 0, "the line")?.chars().take(300).collect();
                if let Some(n) = self.shared.automation.as_mut() {
                    n.engine.meta_note(&text);
                }
                Ok(Value::Nil)
            }
            "automation.state" => {
                let Some(n) = self.shared.automation.as_ref() else {
                    return Ok(Value::Nil);
                };
                let status = n.engine.status();
                match args.first().and_then(Value::as_str) {
                    Some(_) => {
                        let f = feature(0, args)?;
                        Ok(status.feature(f).map_or(Value::Nil, feature_value))
                    }
                    None => Ok(Value::List(
                        status.features.iter().map(feature_value).collect(),
                    )),
                }
            }
            "automation.option" => {
                let opt = arg_str(args, 0, "the option")?;
                let n = self.shared.automation.as_ref();
                Ok(n.and_then(|n| n.meta_setting_now(opt)).unwrap_or_default())
            }
            "automation.take" => {
                let f = feature(0, args)?;
                permitted(self.slot, f)?;
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(no_engine());
                };
                Ok(answer(n.engine.take(&n.world, &me, &name, f)))
            }
            "automation.release" => {
                let f = feature(0, args)?;
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(Value::Bool(false));
                };
                Ok(Value::Bool(n.engine.release(&mut n.world, &me, f)))
            }
            "automation.set" | "automation.set_option" => {
                let (f, on) = if op == "automation.set" {
                    let on = args
                        .get(1)
                        .and_then(Value::as_bool)
                        .ok_or_else(|| bad("automation.set takes true or false"))?;
                    (feature(0, args)?, on)
                } else {
                    let opt = arg_str(args, 0, "the option")?;
                    // The hunt's own options (its fence, Where to Hunt's outdoor settings).
                    if crate::automation::hunt::is_option(opt) {
                        if !self.slot.is_runner() {
                            permitted(self.slot, BotFeature::CombatRoam)?;
                        }
                        let value = match args.get(1) {
                            Some(Value::Bool(b)) => b.to_string(),
                            Some(v) => v
                                .as_str()
                                .map(str::to_owned)
                                .or_else(|| v.as_f64().map(|x| x.to_string()))
                                .unwrap_or_default(),
                            None => String::new(),
                        };
                        let Some(n) = self.shared.automation.as_mut() else {
                            return Ok(no_engine());
                        };
                        return Ok(answer(n.hunt_option(opt, &value).map(|_| ())));
                    }
                    // VTank's options that set one of Pyreal's settings, the value as VTank
                    // writes it; one Pyreal has nothing for says why.
                    if crate::automation::metawords::setting_of(opt).is_some()
                        || crate::automation::metawords::nothing_to_do(opt)
                    {
                        let words =
                            ["opt", "set", opt, &value_text(args.get(1))].map(str::to_owned);
                        return self.automation_word("vt", &words, false);
                    }
                    let Some(f) = vtank_option(opt) else {
                        return Ok(answer(Err(crate::automation::metawords::unavailable(opt)
                            .unwrap_or_else(|| {
                                format!("{opt} is not an option this client's automation has.")
                            }))));
                    };
                    (f, is_on(args.get(1)))
                };
                let runner = self.slot.is_runner();
                if !runner {
                    permitted(self.slot, f)?;
                }
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(no_engine());
                };
                // The chosen meta's option lines rest and wake features rather than switch them.
                if runner && op == "automation.set_option" && n.engine.meta().is_some() {
                    return Ok(answer(n.engine.meta_option(&mut n.world, f, on)));
                }
                Ok(answer(n.engine.switch_by(&mut n.world, &me, &name, f, on)))
            }
            // RynthAi's ranav[]: the route walked, as one JSON line.
            "automation.nav" => Ok(Value::from(
                self.shared
                    .automation
                    .as_ref()
                    .map_or_else(|| "{}".to_owned(), |n| n.ranav()),
            )),
            "automation.route_empty" => Ok(Value::from(
                self.shared
                    .automation
                    .as_ref()
                    .is_none_or(|n| n.route_empty()),
            )),
            #[allow(clippy::cast_possible_truncation)] // coordinates within a cell
            "automation.route_distance" => {
                let from = pyreal_automation::Place {
                    cell: args
                        .first()
                        .and_then(Value::as_i64)
                        .and_then(|c| u32::try_from(c).ok())
                        .unwrap_or(0),
                    x: args.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    y: args.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    z: 0.0,
                };
                Ok(self
                    .shared
                    .automation
                    .as_ref()
                    .and_then(|n| n.route_distance(&from))
                    .map_or(Value::Nil, Value::from))
            }
            // Why a give of every match leaves the item out, RynthAi's `ItemProtectionReason`. For
            // a running meta's (`all`, or `read` once it was appraised) the loot profile counts.
            "automation.give_kept" => {
                let id = arg_id(args, 0)?;
                let to_player = args.get(1).and_then(Value::as_bool).unwrap_or(false);
                let loot = args.get(2).and_then(Value::as_str);
                let loot = loot.filter(|_| self.slot.is_runner());
                let (Some(f), Some(n)) = (self.frame, self.shared.automation.as_mut()) else {
                    return Ok(Value::Nil);
                };
                let why = n.give_kept(f, id, to_player);
                let why = why.or_else(|| n.looting.kept_by_profile(f, id, loot? == "read"));
                Ok(why.map_or(Value::Nil, Value::from))
            }
            "automation.running" => Ok(Value::from(
                match self.shared.automation.as_ref().map(|n| n.engine.phase()) {
                    Some(pyreal_automation::Phase::Running) => "running",
                    Some(pyreal_automation::Phase::Paused { .. }) => "paused",
                    Some(pyreal_automation::Phase::Stopped(_)) => "stopped",
                    Some(pyreal_automation::Phase::Off) | None => "off",
                },
            )),
            // A meta's cast from any stance: its answer, and the step to take first.
            "automation.metas_cast" => {
                if !self.slot.is_runner() {
                    return Err(CallError::Unknown(op.to_owned()));
                }
                let spell = arg_id(args, 0)?;
                let (Some(f), Some(n)) = (self.frame, self.shared.automation.as_mut()) else {
                    return Ok(Value::map().with("answer", 0i64));
                };
                Ok(n.meta_cast(f, spell.0))
            }
            "automation.metas_poll"
            | "automation.metas_publish"
            | "automation.metas_state"
            | "automation.metas_route" => {
                if !self.slot.is_runner() {
                    return Err(CallError::Unknown(op.to_owned()));
                }
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(Value::Nil);
                };
                match op {
                    "automation.metas_poll" => Ok(n.metas_poll()),
                    "automation.metas_publish" => {
                        n.metas_publish(args.first().cloned().unwrap_or(Value::Nil));
                        Ok(Value::Nil)
                    }
                    "automation.metas_state" => {
                        let state = arg_str(args, 0, "the state")?;
                        let old = args.get(1).and_then(Value::as_str);
                        let rule = args
                            .get(2)
                            .and_then(Value::as_i64)
                            .and_then(|i| usize::try_from(i).ok());
                        n.metas_state(state, old, rule);
                        Ok(Value::Nil)
                    }
                    _ => Ok(answer(n.metas_route(
                        args.first().unwrap_or(&Value::Nil),
                        args.get(1).and_then(Value::as_bool).unwrap_or(false),
                    ))),
                }
            }
            "automation.publish" => {
                let f = feature(0, args)?;
                let doing = args
                    .get(1)
                    .and_then(Value::as_str)
                    .map(|t| t.chars().take(200).collect::<String>());
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(no_engine());
                };
                Ok(answer(n.engine.publish(&me, f, doing)))
            }
            other => Err(CallError::Unknown(other.to_owned())),
        }
    }

    /// A bot's command word asked by this plugin: read as the player's are, held to who may ask
    /// it (the client's meta runner, or a plugin with the feature's permissions), and carried out.
    fn automation_word(
        &mut self,
        verb: &str,
        words: &[String],
        resumed: bool,
    ) -> Result<Value, CallError> {
        use crate::automation::metawords::{asker, Asker};
        let runner = self.slot.is_runner();
        let no = |why: &str| Ok(Value::map().with("ok", false).with("why", why));
        let word = match crate::botwords::read(verb, words) {
            Ok(w) => w,
            Err(why) => return no(&why),
        };
        match asker(&word) {
            Asker::Runner if !runner => {
                return no(&format!(
                    "/{verb} {} is answered for the client's own meta runner only.",
                    words.join(" ")
                ))
            }
            Asker::Feature(f) if !runner => feature_permitted(self.slot, f)?,
            _ => {}
        }
        let Some(n) = self.shared.automation.as_mut() else {
            return no("No character is in the world.");
        };
        // A switch a plugin asks is that plugin's, as `automation.set_option` makes it.
        if let crate::botwords::Word::Set(f, on) = word {
            if !(runner && n.engine.meta().is_some()) {
                let me = self.slot.manifest.id.to_string();
                let name = self.slot.manifest.name.clone();
                return Ok(match n.engine.switch_by(&mut n.world, &me, &name, f, on) {
                    Ok(()) => Value::map().with("ok", true).with(
                        "said",
                        format!("{} is now {}.", f.name(), if on { "on" } else { "off" }).as_str(),
                    ),
                    Err(why) => Value::map().with("ok", false).with("why", why.as_str()),
                });
            }
        }
        let said = match word {
            // Said again only as automation starts again: the route walked keeps its place.
            crate::botwords::Word::NavLoad(name) if resumed => n.nav_load(&name, true),
            // A meta's pause that has ended isn't made again by its own end.
            crate::botwords::Word::Pause(_) if resumed => Ok("The pause was made already.".into()),
            word => n.answer_word(verb, word, runner),
        };
        Ok(match said {
            // Empty: what comes of it is said as it happens.
            Ok(said) if said.is_empty() => Value::map().with("ok", true),
            Ok(said) => Value::map().with("ok", true).with("said", said.as_str()),
            Err(why) => Value::map().with("ok", false).with("why", why.as_str()),
        })
    }

    pub(crate) fn capability(&self, op: &str, cap: HostCapability) -> Result<(), CallError> {
        if self.config.capabilities.contains(&cap) {
            Ok(())
        } else {
            Err(CallError::Failed(format!("this host has no {cap} ({op})")))
        }
    }

    /// A movement of the player's character (see [`crate::nav`]): answers its promise's id.
    fn nav(&mut self, name: &str, args: &Value) -> Result<Value, CallError> {
        if name == "nav.path" {
            return self.path(args);
        }
        if name == "nav.where" {
            return self.where_place(args);
        }
        if name == "nav.rooms" {
            return self.rooms_of(args);
        }
        self.capability(name, HostCapability::NavMoveto)?;
        let range = |d: f64| -> Result<f64, CallError> {
            match args.get("range") {
                Value::Nil => Ok(d),
                v => v
                    .as_f64()
                    .filter(|r| r.is_finite() && *r >= 0.0)
                    .ok_or_else(|| bad("a range is a number of meters")),
            }
        };
        let goal = match name {
            "nav.stop" => {
                let me = self.slot.manifest.id.to_string();
                // Given a movement, only that one is stopped.
                let only = args.get("id").as_i64();
                if only.is_some_and(|id| !self.shared.nav.is_running(&me, id)) {
                    return Ok(Value::Nil);
                }
                if let Some(s) = self.shared.nav.stop(&me) {
                    self.shared.actions.settle_later(s);
                }
                return Ok(Value::Nil);
            }
            "nav.release" => {
                // Letting go is always allowed: it touches only the motion this plugin holds.
                let me = self.slot.manifest.id.to_string();
                let key = motion_key(args.get("kind"))?;
                if let Some(s) = self.shared.nav.release(&me, key, self.now()) {
                    self.shared.actions.settle_later(s);
                }
                return Ok(Value::Nil);
            }
            "nav.autorun" => {
                let on = args
                    .get("on")
                    .as_bool()
                    .ok_or_else(|| bad("nav.autorun takes true or false"))?;
                // Letting go of the run lock is always allowed (it touches only the lock this
                // plugin set); setting it is an action like any other.
                if on {
                    if let Some(refused) = self.gate("nav.autorun", AutoDomain::Nav)? {
                        return Ok(Value::Int(refused));
                    }
                    if let Some(refused) = self.yield_to_player("nav.autorun") {
                        return Ok(Value::Int(refused));
                    }
                }
                let me = self.slot.manifest.id.to_string();
                self.shared.nav.ask_run(&me, on);
                let id = self.shared.actions.allocate();
                self.shared.actions.settle_later(crate::actions::Settled {
                    plugin: me,
                    id,
                    action: "nav.autorun",
                    result: Ok(Value::Bool(on)),
                });
                return Ok(Value::Int(id));
            }
            "nav.path_to" | "nav.plan" => return self.journey(name, args),
            "nav.move_to" => {
                let target = match (args.get("object"), args.get("position")) {
                    (o, Value::Nil) if !o.is_nil() => {
                        crate::overlay::Anchor::Object(arg_id(std::slice::from_ref(o), 0)?)
                    }
                    (Value::Nil, p) if !p.is_nil() => {
                        crate::overlay::Anchor::Place(crate::places::from_value(p)?)
                    }
                    _ => return Err(bad("nav.move_to goes to an object or a position")),
                };
                crate::nav::Goal::MoveTo {
                    target,
                    range: range(2.0)?,
                }
            }
            "nav.move_along" => {
                // The host's own steering runs it, which is there where its journeys are.
                self.capability(name, HostCapability::NavJourney)?;
                // A list of places, or the same places packed as parallel lists of numbers.
                let points = crate::places::Points::of(args.get("points"), false)
                    .transpose()?
                    .filter(|p| (1..=crate::nav::PATH_POINTS).contains(&p.len()))
                    .ok_or_else(|| {
                        bad(format!(
                            "nav.move_along goes through a list of 1 to {} places",
                            crate::nav::PATH_POINTS
                        ))
                    })?;
                crate::nav::Goal::MoveAlong {
                    points: points.places()?,
                    range: range(2.0)?,
                }
            }
            "nav.follow" => crate::nav::Goal::Follow {
                object: arg_id(std::slice::from_ref(args.get("object")), 0)?,
                range: range(3.0)?,
                portals: false,
            },
            "nav.face" => crate::nav::Goal::Face {
                heading: args
                    .get("heading")
                    .as_f64()
                    .filter(|h| h.is_finite())
                    .ok_or_else(|| bad("nav.face takes a heading in degrees"))?
                    .rem_euclid(360.0),
                at_once: flag(args.get("at_once"), "nav.face's at_once")?,
            },
            "nav.jump" => crate::nav::Goal::Jump {
                heading: match args.get("heading") {
                    Value::Nil => None,
                    v => Some(
                        v.as_f64()
                            .filter(|h| h.is_finite())
                            .ok_or_else(|| bad("a jump's heading is in degrees"))?
                            .rem_euclid(360.0),
                    ),
                },
                hold: millis(
                    args.get("ms"),
                    0.0,
                    crate::nav::JUMP_MAX_SECS,
                    "a jump's ms",
                )?,
                walk: flag(args.get("walk"), "a jump's walk")?,
                direction: match args.get("direction") {
                    Value::Nil => None,
                    v => Some(match v.as_str() {
                        Some("forward") => NavKey::Forward,
                        Some("backward") => NavKey::Backward,
                        Some("strafe_left") => NavKey::StrafeLeft,
                        Some("strafe_right") => NavKey::StrafeRight,
                        _ => return Err(bad(
                            "a jump's direction is forward, backward, strafe_left or strafe_right",
                        )),
                    }),
                },
                settle: false,
            },
            "nav.sit" => {
                self.capability(name, HostCapability::NavSit)?;
                crate::nav::Goal::Sit
            }
            "nav.motion" => {
                let (key, also) = paired_keys(args.get("kind"), motion_key, "a motion")?;
                crate::nav::Goal::Motion {
                    key,
                    also,
                    // Left out, it is held until the plugin lets it go.
                    secs: match args.get("ms") {
                        Value::Nil => None,
                        ms => Some(millis(
                            ms,
                            0.05,
                            crate::nav::MOTION_MAX_SECS,
                            "a motion's ms",
                        )?),
                    },
                    walk: flag(args.get("walk"), "a motion's walk")?,
                }
            }
            other => return Err(CallError::Unknown(other.to_owned())),
        };
        let action = goal.action();
        if let Some(refused) = self.gate(action, AutoDomain::Nav)? {
            return Ok(Value::Int(refused));
        }
        if let Some(refused) = self.yield_to_player(action) {
            return Ok(Value::Int(refused));
        }
        let id = self.shared.actions.allocate();
        let me = self.slot.manifest.id.to_string();
        if let Some(s) = self.shared.nav.start(&me, id, goal, self.now()) {
            self.shared.actions.settle_later(s);
        }
        Ok(Value::Int(id))
    }

    /// Whether the world lets an action in `domain` run now: what a journey asks to know before
    /// it plans legs of that domain.
    fn may(&self, domain: AutoDomain) -> bool {
        let interactive = self.slot.activation_until >= self.now();
        self.config.policy.allows(domain, interactive) && (interactive || !self.pk_blocked())
    }

    /// Where a journey goes: an object, a place, a cell, or a place this world's store learned (a
    /// portal's destination by its name, or a recall's landing).
    fn travel_target(&self, args: &Value) -> Result<TravelTarget, CallError> {
        let store = self.frame.and_then(|f| f.travel_store);
        if !args.get("object").is_nil() {
            return Ok(TravelTarget::Object(arg_id(
                std::slice::from_ref(args.get("object")),
                0,
            )?));
        }
        if !args.get("position").is_nil() {
            return Ok(TravelTarget::Place(crate::places::from_value(
                args.get("position"),
            )?));
        }
        if let Some(cell) = args.get("cell").as_i64() {
            return u32::try_from(cell)
                .map(|c| TravelTarget::Cell(pyreal_primitives::CellId(c)))
                .map_err(|_| bad("a cell is a cell id"));
        }
        if let Some(name) = args.get("portal").as_str() {
            let store = store.ok_or_else(|| bad("no world's portals are known yet"))?;
            return store
                .portals()
                .iter()
                .filter(|e| e.name.eq_ignore_ascii_case(name) && e.retired.is_none())
                .max_by_key(|e| (e.source, e.verified))
                .and_then(|e| e.to)
                .map(TravelTarget::Place)
                .ok_or_else(|| bad(format!("no portal {name:?} with a known destination")));
        }
        if !args.get("recall").is_nil() {
            let store = store.ok_or_else(|| bad("no world's recalls are known yet"))?;
            let recall = recall_of(args.get("recall"))?;
            let character = self.character_name();
            return store
                .recall_destination(&character, recall)
                .map(TravelTarget::Place)
                .ok_or_else(|| bad(format!("{} has not been used yet", recall.word())));
        }
        Err(bad(
            "a journey goes to an object, a position, a cell, a portal's destination or a recall's",
        ))
    }

    /// The character's name, as its weenie names it (the store keys recalls by it).
    fn character_name(&self) -> String {
        self.frame
            .and_then(|f| f.world.player.and_then(|p| f.world.weenie(p)))
            .map(|w| w.pwd.name.clone())
            .unwrap_or_default()
    }

    /// The walking route to a target, planned by the client and not walked (`nav.path`): from
    /// `from` (an object or a place; the character when absent), ending within `near` metres of
    /// the target when given. Answers the promise's id. Planning moves nothing, so it needs no
    /// domain.
    fn path(&mut self, args: &Value) -> Result<Value, CallError> {
        self.capability("nav.path", HostCapability::NavPath)?;
        let target = self.travel_target(args.get("target"))?;
        let from = match args.get("from") {
            Value::Nil => None,
            v => Some(match v.as_i64().or_else(|| v.get("id").as_i64()) {
                Some(id) => {
                    let id =
                        u32::try_from(id).map_err(|_| bad("an object id is a whole number"))?;
                    self.frame("nav.path")?
                        .places
                        .object(ObjectId(id))
                        .ok_or_else(|| CallError::Failed("nav.path's from has no place".into()))?
                }
                None => crate::places::from_value(v)?,
            }),
        };
        let near = match args.get("near") {
            Value::Nil => None,
            n => {
                let n = n
                    .as_f64()
                    .filter(|n| *n > 0.0 && *n <= MAX_NEAR)
                    .ok_or_else(|| {
                        bad(format!(
                            "nav.path's near is metres, more than 0 and at most {MAX_NEAR}"
                        ))
                    })?;
                #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres up to 50
                Some(n as f32)
            }
        };
        let me = self.slot.manifest.id.to_string();
        let id = self.shared.actions.allocate();
        self.shared.nav.route(&me, id, target, from, near);
        Ok(Value::Int(id))
    }

    /// What ground a place is on, and the stretch of it a walk joins (`nav.where`): answers the
    /// promise's id. It moves nothing, so it needs no domain.
    fn where_place(&mut self, args: &Value) -> Result<Value, CallError> {
        self.capability("nav.where", HostCapability::NavPath)?;
        let at = self.asked_place(args, "nav.where")?;
        let me = self.slot.manifest.id.to_string();
        self.plans_free(&me)?;
        let id = self.shared.actions.allocate();
        self.shared.nav.where_place(&me, id, at);
        Ok(Value::Int(id))
    }

    /// The rooms of the dungeon or building a place is in, and the ways between them
    /// (`nav.rooms`): answers the promise's id. One at a time for each plugin.
    fn rooms_of(&mut self, args: &Value) -> Result<Value, CallError> {
        self.capability("nav.rooms", HostCapability::NavPath)?;
        let at = self.asked_place(args, "nav.rooms")?;
        let me = self.slot.manifest.id.to_string();
        if self.shared.nav.rooms_waiting(&me) {
            return Err(CallError::Failed(
                "nav.rooms answers one at a time: the last one is not answered yet".into(),
            ));
        }
        let id = self.shared.actions.allocate();
        self.shared.nav.rooms_of(&me, id, at);
        Ok(Value::Int(id))
    }

    /// Refuses a plan or route past [`crate::nav::MAX_WAITING_PLANS`] waiting for `plugin`.
    fn plans_free(&self, plugin: &str) -> Result<(), CallError> {
        if self.shared.nav.waiting_plans(plugin) >= crate::nav::MAX_WAITING_PLANS {
            return Err(CallError::Failed(format!(
                "a plugin may wait on at most {} plans and routes at once",
                crate::nav::MAX_WAITING_PLANS
            )));
        }
        Ok(())
    }

    /// The object or place a query asks about (`args.place`).
    fn asked_place(&self, args: &Value, what: &str) -> Result<Position, CallError> {
        let place = args.get("place");
        let at = match place.as_i64().or_else(|| place.get("id").as_i64()) {
            Some(id) => {
                let id = u32::try_from(id).map_err(|_| bad("an object id is a whole number"))?;
                self.frame(what)?
                    .places
                    .object(ObjectId(id))
                    .ok_or_else(|| CallError::Failed(format!("{what}'s object has no place")))?
            }
            None if place.is_nil() => {
                return Err(bad(format!("{what} asks about an object or a place")));
            }
            None => crate::places::from_value(place)?,
        };
        Ok(at)
    }

    /// What a list of places is to keep, from its call's first argument: nil (a page of all of
    /// it), or a table of `name`, `kind`, `landblock`, `near`, `within` and `limit`.
    /// Measured from the character when `within` or `limit` is given without `near`, or when the
    /// ask narrows nothing.
    fn list_filter(&self, args: &[Value]) -> Result<ListFilter, CallError> {
        let character = || self.frame.and_then(|f| f.places.player());
        let Some(v) = args.first().filter(|v| !v.is_nil()) else {
            return Ok(ListFilter {
                near: character(),
                ..ListFilter::default()
            });
        };
        // An empty name keeps every entry: it narrows nothing.
        let name = v
            .get("name")
            .as_str()
            .filter(|n| !n.is_empty())
            .map(str::to_lowercase);
        let kinds = match v.get("kind") {
            k if k.is_nil() => None,
            k => match (k.as_str(), k.as_list()) {
                (Some(one), _) => Some(vec![one.to_owned()]),
                (None, Some(list)) => Some(
                    list.iter()
                        .filter_map(|k| k.as_str().map(str::to_owned))
                        .collect(),
                ),
                _ => return Err(bad("kind is a word or a list of words")),
            },
        };
        #[allow(clippy::cast_possible_truncation)]
        let within = v.get("within").as_f64().map(|w| w as f32);
        let limit = match v.get("limit").as_i64() {
            Some(n) => Some(usize::try_from(n).map_err(|_| bad("limit is a count"))?),
            None => None,
        };
        let landblock = match v.get("landblock").as_i64() {
            Some(n) => Some(u16::try_from(n).map_err(|_| bad("a landblock is 0 to 0xFFFF"))?),
            None => None,
        };
        let narrows = name.is_some() || kinds.is_some() || landblock.is_some() || within.is_some();
        let near = match v.get("near") {
            n if n.is_nil() => (within.is_some() || limit.is_some() || !narrows)
                .then(character)
                .flatten(),
            n => Some(crate::places::from_value(n)?),
        };
        Ok(ListFilter {
            name,
            kinds,
            near,
            within,
            limit,
            landblock,
            from: 0,
        })
    }

    /// A list of places' filter with the page it asks for: its `from`, counted from 1 as
    /// `magic.known`'s pages are (0 is the first too).
    fn list_page(&self, args: &[Value]) -> Result<ListFilter, CallError> {
        let mut filter = self.list_filter(args)?;
        filter.from = match args.first().map_or(&Value::Nil, |v| v.get("from")) {
            f if f.is_nil() => 0,
            f => f
                .as_i64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| bad("from is a whole number, counted from 1"))?
                .saturating_sub(1),
        };
        Ok(filter)
    }

    /// A journey (`nav.path_to`) or its plan (`nav.plan`): answers the promise's id.
    fn journey(&mut self, name: &str, args: &Value) -> Result<Value, CallError> {
        self.capability(name, HostCapability::NavJourney)?;
        let target = self.travel_target(args.get("target"))?;
        let (allow, show) = journey_allow(args.get("opts"), self.may(AutoDomain::Buff))?;
        let me = self.slot.manifest.id.to_string();
        if name == "nav.plan" {
            self.plans_free(&me)?;
            let id = self.shared.actions.allocate();
            self.shared.nav.plan(&me, id, target, allow);
            return Ok(Value::Int(id));
        }
        if let Some(refused) = self.gate("nav.path_to", AutoDomain::Nav)? {
            return Ok(Value::Int(refused));
        }
        if let Some(refused) = self.yield_to_player("nav.path_to") {
            return Ok(Value::Int(refused));
        }
        let id = self.shared.actions.allocate();
        for s in self.shared.nav.start_journey(&me, id, target, allow, show) {
            self.shared.actions.settle_later(s);
        }
        Ok(Value::Int(id))
    }

    /// Stop attacking: the attack being charged, sent or repeated is cancelled at once, not
    /// behind the queue, and this plugin's attacks in the queue or in flight fail as `stopped`.
    /// Answers its promise's id, settled at the next frame.
    ///
    /// Stopping its own attack is always allowed, with no gesture, permission or leave of the
    /// world: a plugin never leaves the character fighting. Cancelling an attack it did not start
    /// (the player's) is an action in combat like any other.
    fn combat_stop(&mut self) -> Result<Value, CallError> {
        self.frame("combat.stop")?;
        let me = self.slot.manifest.id.to_string();
        let stopped = self.shared.actions.stop_attacks(&me);
        let own = !stopped.is_empty() || self.shared.actions.is_last_attacker(&me);
        if !own {
            if let Some(refused) = self.gate("combat.stop", AutoDomain::Combat)? {
                return Ok(Value::Int(refused));
            }
        }
        for s in stopped {
            self.shared.actions.settle_later(s);
        }
        self.shared.abort_attack = true;
        let id = self.shared.actions.allocate();
        self.shared.actions.settle_later(crate::actions::Settled {
            plugin: me,
            id,
            action: "combat.stop",
            result: Ok(Value::Nil),
        });
        Ok(Value::Int(id))
    }

    /// A pre-game operation (see [`crate::session`]): answers its promise's id.
    fn session_op(&mut self, name: &str, args: &Value) -> Result<Value, CallError> {
        self.capability(name, HostCapability::SessionPregame)?;
        self.frame(name)?;
        let Some(frame) = self.frame else {
            return Ok(Value::Nil);
        };
        let interactive = self.slot.activation_until >= frame.local_time;
        let me = self.slot.manifest.id.to_string();
        let action: &'static str = match name {
            "session.select_character" => "session.select_character",
            "session.logout" => "session.logout",
            "session.quit" => "session.quit",
            other => return Err(CallError::Unknown(other.to_owned())),
        };
        let notice = match args.get("notice") {
            v if action == "session.logout" && *v != Value::Nil => {
                Some(v.as_str().ok_or_else(|| bad("notice is text"))?)
            }
            _ => None,
        };
        if !self.config.policy.allows_session(interactive) {
            return Ok(Value::Int(self.shared.actions.refuse(
                &me,
                action,
                "denied_by_world",
            )));
        }
        let id = self.shared.actions.allocate();
        if let Some(s) = self.shared.session.request(&me, id, name, args, frame)? {
            self.shared.actions.settle_later(s);
        }
        // A host with no character screen of its own logs out without it.
        if let Some(text) = notice.filter(|_| {
            self.config
                .capabilities
                .contains(&HostCapability::SessionNotice)
        }) {
            let plugin = crate::notice_name(&self.slot.manifest);
            self.shared.session.set_notice(plugin, text);
        }
        Ok(Value::Int(id))
    }

    /// A message to this plugin's copies in the other clients (see [`crate::peers`]).
    fn peers_send(&mut self, args: &[Value]) -> Result<Value, CallError> {
        self.capability("peers.send", HostCapability::PeersLocal)?;
        if self.config.policy.peers_local == Some(0) {
            return Err(CallError::Failed(
                "this server allows no coordination between clients".into(),
            ));
        }
        let channel = arg_str(args, 0, "the channel")?.to_owned();
        let data = args.get(1).cloned().unwrap_or_default().to_json();
        if data.len() > crate::peers::MAX_MESSAGE {
            return Err(CallError::Failed(format!(
                "a message is limited to {} bytes",
                crate::peers::MAX_MESSAGE
            )));
        }
        let now = self.now();
        let sends = &mut self.slot.peer_sends;
        while sends.front().is_some_and(|t| now - t >= 1.0) {
            sends.pop_front();
        }
        if sends.len() >= crate::peers::SENDS_PER_SECOND {
            return Err(CallError::Failed(format!(
                "a plugin may send at most {} messages a second",
                crate::peers::SENDS_PER_SECOND
            )));
        }
        sends.push_back(now);
        self.shared.peers_out.push(crate::peers::PeerMessage {
            from: self.shared.character.clone().unwrap_or_default(),
            plugin: self.slot.manifest.id.to_string(),
            channel,
            data,
            client: String::new(),
        });
        Ok(Value::Nil)
    }

    /// A file the player picks (see [`crate::import`]): answers its promise's id.
    fn files_import(&mut self, args: &Value) -> Result<Value, CallError> {
        let extensions = match args.get("extensions") {
            Value::Nil => Vec::new(),
            v => v
                .as_list()
                .ok_or_else(|| bad("extensions is a list of file extensions"))?
                .iter()
                .filter_map(Value::as_str)
                .map(|e| e.trim_start_matches('.').to_owned())
                .collect(),
        };
        let id = self.shared.actions.allocate();
        self.shared.import_requests.push(crate::import::Request {
            plugin: self.slot.manifest.id.to_string(),
            name: self.slot.manifest.name.clone(),
            id,
            prompt: args.get("prompt").as_str().unwrap_or("a file").to_owned(),
            extensions,
        });
        Ok(Value::Int(id))
    }

    /// `bindings.capture`, `bindings.bind` or `bindings.unbind`, after the player's gesture:
    /// answers its promise's id; the host's prompt, or the client, answers it.
    fn bindings_request(&mut self, name: &'static str, a: &Value) -> Result<Value, CallError> {
        use crate::bindings::Request;
        self.capability(name, HostCapability::Bindings)?;
        if self.slot.activation_until < self.now() {
            return Err(CallError::Failed(format!(
                "{name} can only follow the player's click or command"
            )));
        }
        let me = self.slot.manifest.id.to_string();
        match name {
            "bindings.capture" => {
                let asker = format!(
                    "{} {} ({me})",
                    crate::shown::bounded(&self.slot.manifest.name, crate::shown::NAME),
                    crate::shown::bounded(
                        &self.slot.manifest.version.to_string(),
                        crate::shown::NAME
                    ),
                );
                let id = self.shared.actions.allocate();
                self.shared.bindings.capture(id, &me, asker);
                Ok(Value::Int(id))
            }
            "bindings.bind" => {
                let token = a
                    .get("token")
                    .as_i64()
                    .and_then(|t| u64::try_from(t).ok())
                    .ok_or_else(|| bad("bindings.bind takes a token from bindings.capture"))?;
                if !self.shared.bindings.holds(&me, token) {
                    return Err(CallError::Failed(
                        "that token is no key the player gave this plugin".to_owned(),
                    ));
                }
                let target = self
                    .shared
                    .bindings
                    .target(&me, a.get("target"), true)
                    .map_err(bad)?
                    .ok_or_else(|| bad("bindings.bind names what the key is given to"))?;
                let id = self.shared.actions.allocate();
                self.shared
                    .bindings
                    .request(&me, name, Request::Bind { id, target, token });
                Ok(Value::Int(id))
            }
            _ => {
                let key = a
                    .get("key")
                    .as_str()
                    .ok_or_else(|| bad("bindings.unbind names the key, as bindings.of gives it"))?
                    .to_owned();
                let target = self
                    .shared
                    .bindings
                    .target(&me, a.get("target"), false)
                    .map_err(bad)?
                    .ok_or_else(|| CallError::Failed("that command has no key".to_owned()))?;
                let id = self.shared.actions.allocate();
                self.shared
                    .bindings
                    .request(&me, name, Request::Unbind { id, target, key });
                Ok(Value::Int(id))
            }
        }
    }

    /// A call to another plugin's service (see [`crate::services`]): answers its promise's id.
    fn services_call(&mut self, args: &Value) -> Result<Value, CallError> {
        let plugin = args
            .get("plugin")
            .as_str()
            .ok_or_else(|| bad("services.call names the plugin"))?
            .to_owned();
        let service = args
            .get("service")
            .as_str()
            .ok_or_else(|| bad("services.call names the service"))?
            .to_owned();
        let payload = args.get("args").clone();
        if payload.to_json().len() > crate::services::MAX_PAYLOAD {
            return Err(CallError::Failed(format!(
                "a call's arguments are at most {} bytes",
                crate::services::MAX_PAYLOAD
            )));
        }
        let now = self.now();
        let calls = &mut self.slot.service_calls;
        while calls.front().is_some_and(|t| now - t >= 1.0) {
            calls.pop_front();
        }
        if calls.len() >= crate::services::CALLS_PER_SECOND {
            return Err(CallError::Failed(format!(
                "a plugin may call at most {} services a second",
                crate::services::CALLS_PER_SECOND
            )));
        }
        calls.push_back(now);
        let id = self.shared.actions.allocate();
        self.shared
            .service_calls
            .push(crate::services::ServiceCall {
                id,
                caller: self.slot.manifest.id.to_string(),
                provider: plugin,
                service,
                args: payload,
                gesture: self.slot.activation_until >= now,
            });
        Ok(Value::Int(id))
    }

    /// One of the status board's operations (see [`crate::status`]). Publishing needs no
    /// permission, as offering a service needs none; reading and subscribing are `plugins.call`'s,
    /// as calling a service is.
    fn status(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        self.capability(op, HostCapability::Status)?;
        let me = self.slot.manifest.id.to_string();
        let refused = |r: crate::status::Refusal| CallError::Failed(r.text());
        let board = &mut self.shared.status;
        if op == "status.publish" {
            let key = arg_str(args, 0, "the key")?;
            let value = args.get(1).cloned().unwrap_or_default();
            board.publish(&me, key, value).map_err(refused)?;
            return Ok(Value::Nil);
        }
        if !self.slot.has(Permission::PluginsCall) {
            return Err(CallError::Failed(format!(
                "{op} needs the plugins.call permission"
            )));
        }
        let plugin = arg_str(args, 0, "the plugin's id")?;
        match op {
            "status.read" => {
                let key = arg_str(args, 1, "the key")?;
                Ok(board.read(plugin, key).cloned().unwrap_or_default())
            }
            "status.read_all" => Ok(board.read_all(plugin)),
            "status.subscribe" => {
                board.subscribe(&me, plugin).map_err(refused)?;
                Ok(Value::Nil)
            }
            "status.unsubscribe" => {
                board.unsubscribe(&me, plugin);
                Ok(Value::Nil)
            }
            _ => Err(CallError::Unknown(op.to_owned())),
        }
    }

    /// An HTTPS request (see [`crate::net`]): answers its promise's id. A request goes out only
    /// when the manifest names `net.http` and lists the request's domain; otherwise its promise
    /// fails, saying which is missing.
    fn net_fetch(&mut self, args: &Value) -> Result<Value, CallError> {
        self.capability("net.fetch", HostCapability::NetHttp)?;
        let (request, image) = crate::net::request_of(args)?;
        let (host, port) = crate::net::https_authority(&request.url)
            .ok_or_else(|| bad("net.fetch reaches https:// URLs only, to a host name"))?;
        let missing = if !self.slot.has(Permission::NetHttp) {
            Some("this plugin's manifest does not name net.http".to_owned())
        } else if !self.slot.manifest.admits(host, port) {
            Some(format!(
                "{host}:{port} is not among the domains this plugin's manifest lists"
            ))
        } else {
            None
        };
        if let Some(why) = missing {
            let me = self.slot.manifest.id.to_string();
            return Ok(Value::Int(self.shared.actions.refuse(
                &me,
                "net.fetch",
                &why,
            )));
        }
        if self.slot.net_in_flight >= crate::net::IN_FLIGHT {
            return Err(CallError::Failed(format!(
                "a plugin may have at most {} requests outstanding",
                crate::net::IN_FLIGHT
            )));
        }
        self.slot.net_in_flight += 1;
        let id = self.shared.actions.allocate();
        self.shared
            .net_pending
            .insert(id, (self.slot.manifest.id.to_string(), image));
        self.shared.net_out.push((id, request));
        Ok(Value::Int(id))
    }

    /// A marker (see [`crate::overlay`]): answers its id.
    fn overlay_add(&mut self, args: &[Value]) -> Result<Value, CallError> {
        let kind = crate::overlay::Kind::parse(arg_str(args, 0, "the marker kind")?)
            .ok_or_else(|| bad("a marker is world, radar, map, arrow, shape or nametags"))?;
        self.capability("markers", kind.capability())?;
        let m = crate::overlay::Marker::from_value(
            kind,
            args.get(1).unwrap_or(&Value::Nil),
            self.now(),
        )?;
        // One arrow and one nametags layer a plugin: a new one replaces the old.
        if matches!(
            kind,
            crate::overlay::Kind::Arrow | crate::overlay::Kind::Nametags
        ) {
            self.slot.markers.retain(|_, m| m.kind != kind);
        }
        if self.slot.markers.len() >= crate::overlay::MAX_MARKERS {
            return Err(CallError::Failed(format!(
                "a plugin may keep at most {} markers",
                crate::overlay::MAX_MARKERS
            )));
        }
        if let Some(style) = &m.style {
            let paths = self
                .slot
                .markers
                .values()
                .filter(|k| k.style.is_some())
                .count();
            if paths >= crate::overlay::MAX_PATHS {
                return Err(CallError::Failed(format!(
                    "a plugin may keep at most {} paths",
                    crate::overlay::MAX_PATHS
                )));
            }
            if let pyreal_client_contract::overlay::PathLook::Image(name) = &style.look {
                if !self.slot.pictures.kept.contains_key(name) {
                    return Err(CallError::BadArgs(format!(
                        "the plugin has no picture {name:?} (a PNG of its package, at most {} pixels a side)",
                        crate::pictures::MAX_SIDE
                    )));
                }
            }
        }
        self.shared.next_marker += 1;
        let id = self.shared.next_marker;
        self.slot.markers.insert(id, m);
        Ok(Value::Int(id))
    }

    /// `quests.abandon`: refused at once, nothing sent, for a contract the character does not hold
    /// or on a world whose game has no contracts; otherwise an action like any other.
    fn abandon_contract(&mut self, args: &Value) -> Result<Value, CallError> {
        const NAME: &str = "quests.abandon";
        self.capability(NAME, HostCapability::Quests)?;
        let frame = self.frame(NAME)?;
        let id = args
            .get("id")
            .as_i64()
            .and_then(|i| u32::try_from(i).ok())
            .filter(|i| *i != 0)
            .ok_or_else(|| bad("quests.abandon takes a contract's number"))?;
        let interactive = self.slot.activation_until >= frame.local_time;
        if !interactive && crate::actions::gesture_only(NAME) {
            return Err(CallError::Failed(format!(
                "{NAME} can only follow the player's click or command"
            )));
        }
        let me = self.slot.manifest.id.to_string();
        let era = frame
            .view
            .era()
            .map(pyreal_client_contract::EraView::features);
        if pyreal_client_contract::era::EraSurface::Contracts.refused(era) {
            return Ok(Value::Int(self.shared.actions.refuse(
                &me,
                NAME,
                "unavailable (this server has no contracts)",
            )));
        }
        if !frame.world.contract_trackers().contains_key(&id) {
            return Ok(Value::Int(self.shared.actions.refuse(
                &me,
                NAME,
                "refused by the client",
            )));
        }
        self.act(NAME, args)
    }

    /// `quests.refresh_flags`: ask the server for the character's quest flags, sending
    /// [`crate::quest_flags::ASK`] and the line that bounds its answer (or
    /// [`crate::quest_flags::ASK_LOG`] alone) from the plugin's own chat allowance; or join the request already out, which costs nothing. Answers the promise's id,
    /// settled with the answer.
    fn refresh_flags(&mut self) -> Result<Value, CallError> {
        const NAME: &str = "quests.refresh_flags";
        self.capability(NAME, HostCapability::QuestsFlags)?;
        let frame = self.frame(NAME)?;
        if frame.world.player.is_none() {
            return Err(CallError::Failed(format!(
                "{NAME} needs a character in the world"
            )));
        }
        let log = frame.world.journal.quest_log();
        let now = self.now();
        let me = self.slot.manifest.id.to_string();
        if !self.shared.quest_flags.asking() {
            let pace = &mut self.slot.chat_pace;
            if pace.room(now) < crate::quest_flags::LINES {
                return Err(CallError::Failed(
                    "a plugin may send one chat line a second (three at once), and asking for \
                     the quest flags takes two"
                        .into(),
                ));
            }
            for _ in 0..crate::quest_flags::LINES {
                pace.note(now);
            }
        }
        let id = self.shared.actions.allocate();
        if self.shared.quest_flags.ask(now, (me, id)) {
            use crate::quest_flags::{ASK, ASK_LOG, BOUND};
            let ask: &[&str] = if log { &[ASK_LOG] } else { &[ASK, BOUND] };
            self.shared
                .chat_out
                .extend(ask.iter().map(|l| (*l).to_owned()));
        }
        Ok(Value::Int(id))
    }

    /// Queue the action `name` for this plugin (see [`crate::actions`]): answers its id.
    fn act(&mut self, name: &str, args: &Value) -> Result<Value, CallError> {
        let frame = self.frame(name)?;
        let now = frame.local_time;
        let interactive = self.slot.activation_until >= now;
        if !interactive && crate::actions::gesture_only(name) {
            return Err(CallError::Failed(format!(
                "{name} can only follow the player's click or command"
            )));
        }
        let me = self.slot.manifest.id.to_string();
        let plan = crate::actions::plan_for(&me, name, args, frame)?;
        if interactive {
            // A gesture is behind it: the world's rule for a gesture decides, below.
        } else if let Some(d) = plan.domain {
            if !self.config.policy.allows(d, false) || self.pk_blocked() {
                let id = self
                    .shared
                    .actions
                    .refuse(&me, plan.kind.name(), "denied_by_world");
                return Ok(Value::Int(id));
            }
            let yields = plan.kind.yields_to_player();
            if let Some(id) = self.yield_to_automation(plan.kind.name(), d, yields) {
                return Ok(Value::Int(id));
            }
        }
        if let (true, Some(d)) = (interactive, plan.domain) {
            if !self.config.policy.allows(d, true) {
                let id = self
                    .shared
                    .actions
                    .refuse(&me, plan.kind.name(), "denied_by_world");
                return Ok(Value::Int(id));
            }
        }
        self.shared.actions.push(&me, plan, now).map(Value::Int)
    }

    /// What the loot matcher needs to know about the character, with the names of `item`'s
    /// spells.
    fn loot_character(&self, frame: &HookFrame<'_>, item: ObjectId) -> crate::loot::Character {
        let view = frame.view;
        let mut ch = crate::loot::Character {
            level: frame
                .world
                .player_qualities()
                .map_or(0, |q| i64::from(q.inq_int(25))),
            ..crate::loot::Character::default()
        };
        for s in view.skills() {
            ch.skills
                .insert(s.id, (i64::from(s.effective), i64::from(s.level)));
        }
        if let Some(p) = frame.world.player {
            let cap = view.items_capacity(p).unwrap_or(102);
            let used = i32::try_from(view.container_contents(p).len()).unwrap_or(i32::MAX);
            ch.main_pack_free = i64::from(cap.saturating_sub(used).max(0));
        }
        for s in crate::reads::spells(frame.world, item) {
            if let Some(e) = view.spell(s) {
                ch.spell_names.insert(s, e.name);
            }
        }
        ch
    }

    fn loot_profile(&self, args: &[Value]) -> Result<&crate::loot::Profile, CallError> {
        args.first()
            .and_then(Value::as_i64)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| self.slot.loot_profiles.get(i))
            .ok_or_else(|| bad("not a loot profile of this plugin"))
    }

    fn window_mut(&mut self, args: &[Value]) -> Result<&mut Window, CallError> {
        let id = arg_str(args, 0, "the window id")?;
        self.slot
            .windows
            .get_mut(id)
            .ok_or_else(|| bad(format!("no window {id:?}")))
    }
}

/// What a script asks of the host, held to its list ([`rules`]) and the player's ticks.
impl Call<'_, '_> {
    /// Whether the script may do what is of `class`; `what` names it for the refusal.
    fn script_may(&mut self, class: Class, what: &str) -> Result<(), CallError> {
        let need = match class {
            Class::Free => return Ok(()),
            Class::Needs(a) => a,
            Class::ByContent | Class::Refused => {
                return Err(CallError::Failed(format!(
                    "not_allowed: no script may use {what}"
                )))
            }
        };
        let Some(sc) = self.slot.script.as_deref_mut() else {
            return Ok(());
        };
        if sc.grants.contains(&need) {
            return Ok(());
        }
        if sc.denied.insert(need) {
            sc.console.print(&format!(
                "Pyreal did not let this script {}. Tick it in the Lua window to allow it.",
                need.doing()
            ));
        }
        Err(CallError::Failed(format!(
            "not_allowed: this script may not {}",
            need.doing()
        )))
    }

    /// Whether `id` is in the character's own packs, or is the character.
    fn is_carried(&self, id: ObjectId) -> bool {
        let Some(w) = self.frame.map(|f| f.world) else {
            return false;
        };
        let Some(me) = w.player else {
            return false;
        };
        let mut at = Some(id);
        for _ in 0..4 {
            match at {
                Some(i) if i == me => return true,
                Some(i) => at = w.weenie(i).and_then(|x| x.pwd.container_id),
                None => return false,
            }
        }
        false
    }

    /// Room for one more line of chat now: three in any three seconds.
    fn chat_turn(&mut self) -> Result<(), CallError> {
        let now = self.now();
        if self.slot.chat_pace.try_send(now) {
            return Ok(());
        }
        Err(CallError::Failed(
            "a plugin may send one chat line a second (three at once)".into(),
        ))
    }

    /// The class of an action that goes by what it is done to.
    fn act_class(&self, name: &str, a: &Value) -> [Class; 2] {
        let id = |key: &str| {
            a.get(key)
                .as_i64()
                .and_then(|i| u32::try_from(i).ok())
                .map(ObjectId)
        };
        match name {
            "items.move" | "items.split" | "items.merge" => {
                let to = if name == "items.merge" {
                    id("target")
                } else {
                    id("container")
                };
                // Nowhere named is the main pack.
                let own = to.map_or(name != "items.merge", |t| self.is_carried(t));
                let into = if own {
                    Class::Free
                } else {
                    Class::Needs(Ability::Items)
                };
                [Class::Needs(Ability::Act), into]
            }
            "social.answer" => {
                let asked = self.frame.and_then(|f| {
                    let context = u32::try_from(a.get("question").as_i64()?).ok()?;
                    let q = f.world.character_questions.get(context)?;
                    Some(q.confirmation_type)
                });
                match asked {
                    // An allegiance's or a fellowship's.
                    Some(1 | 4) => [Class::Needs(Ability::Social), Class::Free],
                    _ => [Class::Needs(Ability::Items), Class::Needs(Ability::Social)],
                }
            }
            _ => [Class::Refused; 2],
        }
    }

    /// A script's operation: refused, answered here, or none for the host to answer as a
    /// plugin's.
    fn script_op(&mut self, op: &str, args: &[Value]) -> Result<Option<Value>, CallError> {
        match rules::operation(op).unwrap_or(Class::Refused) {
            Class::ByContent => {}
            class => self.script_may(class, op)?,
        }
        match op {
            "act.request" => {
                let name = arg_str(args, 0, "the action")?;
                match rules::action(name).unwrap_or(Class::Refused) {
                    Class::ByContent => {
                        let a = args.get(1).cloned().unwrap_or_else(Value::map);
                        for class in self.act_class(name, &a) {
                            self.script_may(class, name)?;
                        }
                    }
                    class => self.script_may(class, name)?,
                }
                Ok(None)
            }
            "automation.set" | "automation.take" => {
                let f = BotFeature::parse(arg_str(args, 0, "the activity")?);
                let on = op == "automation.take" || is_on(args.get(1));
                if on && f.is_some_and(rules::feature_loses_items) {
                    self.script_may(Class::Needs(rules::Ability::Items), op)?;
                }
                Ok(None)
            }
            "automation.set_option" => {
                let opt = arg_str(args, 0, "the option")?;
                self.script_may(rules::option(opt), op)?;
                if is_on(args.get(1)) && vtank_option(opt).is_some_and(rules::feature_loses_items) {
                    self.script_may(Class::Needs(rules::Ability::Items), op)?;
                }
                Ok(None)
            }
            "automation.command" => {
                let (verb, words) = command_words(args)?;
                // What cannot be read is refused in its own words further on.
                let Ok(word) = crate::botwords::read(&verb, &words) else {
                    return Ok(None);
                };
                let line = format!("/{verb} {}", words.join(" "));
                self.script_may(rules::word(&word), &line)?;
                if rules::word_loses_items(&word) {
                    self.script_may(Class::Needs(rules::Ability::Items), &line)?;
                }
                let crate::botwords::Word::MetaLine(line) = word else {
                    return Ok(None);
                };
                // The words metas use items and people by: the runner carries them out.
                let no = |why: &str| Some(Value::map().with("ok", false).with("why", why));
                let Some(n) = self.shared.automation.as_mut() else {
                    return Ok(no("No character is in the world."));
                };
                Ok(match n.metas.run_line(&line, true) {
                    Ok(()) => Some(Value::map().with("ok", true)),
                    Err(why) => no(&why),
                })
            }
            // Its last word: why it ended.
            "rynth.ended" => {
                let why = args.first().and_then(Value::as_str).unwrap_or("finished");
                let why = crate::shown::bounded(why, crate::shown::LINE);
                if let Some(sc) = self.slot.script.as_deref_mut() {
                    sc.ended = Some(why);
                }
                Ok(Some(Value::Nil))
            }
            "events.subscribe" | "events.unsubscribe" => {
                let name = arg_str(args, 0, "the event name")?;
                if !events::is_own(name) {
                    return Ok(None);
                }
                if let Some(sc) = self.slot.script.as_deref_mut() {
                    if op == "events.subscribe" {
                        sc.hears.insert(name.to_owned());
                    } else {
                        sc.hears.remove(name);
                    }
                }
                Ok(Some(Value::Nil))
            }
            // The line the player typed that this script is being told of goes nowhere.
            "rynth.eat" => {
                let script = self.slot.script.as_deref_mut();
                let Some(input) = script.and_then(|s| s.input.as_mut()) else {
                    return Err(bad("a line is eaten only while the script is told of it"));
                };
                *input = true;
                Ok(Some(Value::Nil))
            }
            // A tell to an object by id: a townsperson hears one too.
            "rynth.tell" => {
                let to = ObjectId(arg_u32(args, 0, "the object's id")?);
                let text = arg_str(args, 1, "the message")?.trim().to_owned();
                if !pyreal_plugin_api::pace::chat_line_fits(&text) {
                    return Err(bad("a chat line is one line of at most 400 characters"));
                }
                let world = self.frame(op)?.world;
                if world.weenie(to).is_none() {
                    return Err(bad("the client does not know that object"));
                }
                let conversion = &*world.chat.text_conversion;
                if pyreal_client_runtime::frame_hook::submitted_line(conversion, &text).is_none() {
                    return Err(bad("the line has characters the client cannot send"));
                }
                self.chat_turn()?;
                self.shared.tells_out.push((to, text));
                Ok(Some(Value::Nil))
            }
            "rynth.combat_info" => Ok(Some(self.spell_owners())),
            "rynth.combat_take" => {
                let want = args.first().unwrap_or(&Value::Nil);
                let mut kinds: Vec<Kind> = Kind::ALL.into();
                kinds.retain(|k| want.get(k.key()).as_bool() == Some(true));
                let name = self.script_name();
                if let Some(n) = self.shared.automation.as_ref() {
                    kinds = n.script_spells().0.take(&name, &kinds);
                }
                let mut answer = self.spell_owners();
                for k in Kind::ALL {
                    answer = answer.with(k.key(), kinds.contains(&k));
                }
                if let Some(sc) = self.slot.script.as_deref_mut() {
                    sc.chooses = kinds.into_iter().collect();
                }
                Ok(Some(answer))
            }
            "rynth.combat_answer" => {
                let a = args.first().unwrap_or(&Value::Nil);
                let number = |key: &str| {
                    let n = a.get(key).as_i64().unwrap_or(0);
                    u32::try_from(n).map_err(|_| bad(format!("{key} is a whole number")))
                };
                let kind = a.get("kind").as_str().and_then(Kind::from_key);
                let kind = kind.ok_or_else(|| bad("the kind is \"attack\" or \"heal\""))?;
                let flag = |key: &str| a.get(key).as_bool().unwrap_or(false);
                let pick = Pick {
                    spell: number("spell")?,
                    target: number("target")?,
                    area: flag("area"),
                    no_judge: flag("nojudge"),
                };
                let (seq, name) = (number("seq")?, self.script_name());
                let spells = self.shared.automation.as_ref().map(|n| n.script_spells());
                let taken = spells.is_some_and(|(s, now)| s.answer(&name, kind, seq, pick, now));
                Ok(Some(Value::Bool(taken)))
            }
            "ui.immediate.icon" => {
                let texture = arg_u32(args, 0, "the texture's id")?;
                let id = arg_u32(args, 2, "the picture's id")?;
                let what = match arg_str(args, 1, "the kind of picture")? {
                    "icon" => Picture::Icon(id),
                    "object" => {
                        let view = self.frame(op)?.view;
                        // One not told of yet may be soon.
                        let Some(d) = view.slot_decoration(ObjectId(id)) else {
                            return Ok(Some(Value::Bool(false)));
                        };
                        Picture::Object(d)
                    }
                    "spell" => {
                        let s = self.frame(op)?.view.spell(id);
                        let s = s.ok_or_else(|| bad(format!("there is no spell {id}")))?;
                        Picture::Spell {
                            icon: s.icon.map_or(0, |d| d.0),
                            power: s.icon_power,
                            bitfield: s.bitfield,
                        }
                    }
                    _ => return Err(bad("a picture is an icon, an object or a spell")),
                };
                let made = self.data.picture(&what);
                let (w, h, rgba) = made.ok_or_else(|| bad(format!("there is no picture {id}")))?;
                let textures = &mut self.slot.immediate_textures;
                textures.make(texture, w, h, Some(&rgba)).map_err(bad)?;
                Ok(Some(Value::Bool(true)))
            }
            "files.delete_data" => {
                let path = arg_str(args, 0, "the file's path")?;
                check_data_path(path)?;
                let id = self.slot.folder();
                let deleted = self.files.delete(&id, path).map(|()| Value::Bool(true));
                deleted.map(Some).map_err(CallError::Failed)
            }
            "rynth.huds" => {
                let huds = args.first().and_then(Value::as_list).unwrap_or_default();
                let huds = huds
                    .iter()
                    .take(crate::scripts::MAX_HUDS)
                    .filter_map(|h| {
                        Some(crate::scripts::Hud {
                            id: h.get("id").as_i64()?,
                            name: crate::shown::bounded(
                                h.get("name").as_str()?,
                                crate::shown::NAME,
                            ),
                            title: h
                                .get("title")
                                .as_str()
                                .map(|t| crate::shown::bounded(t, crate::shown::NAME)),
                            shown: h.get("shown").as_bool().unwrap_or(false),
                            bar: h.get("bar").as_bool().unwrap_or(true),
                            frameless: h.get("frameless").as_bool().unwrap_or(false),
                            no_pop_out: h.get("no_pop_out").as_bool().unwrap_or(false),
                            error: h
                                .get("error")
                                .as_str()
                                .map(|e| crate::shown::bounded(e, crate::shown::LINE)),
                        })
                    })
                    .collect();
                if let Some(sc) = self.slot.script.as_deref_mut() {
                    sc.list_huds(huds);
                }
                self.settle_frame();
                Ok(Some(Value::Nil))
            }
            _ => Ok(None),
        }
    }
}

impl Call<'_, '_> {
    fn script_name(&self) -> String {
        let script = self.slot.script.as_deref();
        script.map(|s| s.name.clone()).unwrap_or_default()
    }

    /// The scripts that choose the attack and the heal spells.
    fn spell_owners(&self) -> Value {
        let spells = self.shared.automation.as_ref().map(|n| n.script_spells().0);
        let owner = |k: Kind| spells.as_ref().and_then(|s| s.owner(k));
        Value::map()
            .with("attack_owner", owner(Kind::Attack))
            .with("heal_owner", owner(Kind::Heal))
    }

    /// The last frame in line with where the pointer is, a script's with only what the script may
    /// show of it.
    fn settle_frame(&mut self) {
        let slot = &mut *self.slot;
        if let Some(frame) = slot.immediate.as_mut() {
            let me = slot.manifest.id.as_str();
            windows::settle(frame, me, slot.script.as_deref(), self.shared);
        }
    }
}

impl HostCalls for Call<'_, '_> {
    #[allow(clippy::too_many_lines)]
    fn call(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        // An operation newer than the contract the plugin declares answers as on an older host.
        if let Some(since) = pyreal_plugin_api::schema::op_since(op) {
            if !self.config.admits(&self.slot.manifest, op, since) {
                return Err(CallError::Unknown(op.to_owned()));
            }
        }
        if self.slot.script.is_some() {
            if let Some(answer) = self.script_op(op, args)? {
                return Ok(answer);
            }
        }
        match op {
            "ui.immediate.frame" => {
                self.capability(op, HostCapability::UiImmediate)?;
                let data = args.get(1).and_then(Value::as_bytes).unwrap_or_default();
                let frame =
                    pyreal_plugin_immediate::Frame::read(args.first().unwrap_or(&Value::Nil), data)
                        .map_err(bad)?;
                self.slot.immediate = Some(frame);
                self.settle_frame();
                Ok(Value::Nil)
            }
            "ui.immediate.texture" => {
                self.capability(op, HostCapability::UiImmediate)?;
                let id = arg_u32(args, 0, "the texture's id")?;
                let pixels = args.get(4).and_then(Value::as_bytes);
                let textures = &mut self.slot.immediate_textures;
                match args.get(3) {
                    None | Some(Value::Nil) => {
                        let width = arg_u32(args, 1, "the width")?;
                        let height = arg_u32(args, 2, "the height")?;
                        textures.make(id, width, height, pixels).map_err(bad)?;
                    }
                    Some(Value::List(r)) if r.len() == 4 => {
                        let n = |i: usize| arg_u32(r, i, "a region's number");
                        let region = [n(0)?, n(1)?, n(2)?, n(3)?];
                        let pixels = pixels.ok_or_else(|| bad("a region update has its pixels"))?;
                        textures.region(id, region, pixels).map_err(bad)?;
                    }
                    Some(_) => return Err(bad("a region is [x, y, width, height]")),
                }
                Ok(Value::Nil)
            }
            "ui.immediate.copy" => {
                self.capability(op, HostCapability::UiImmediateText)?;
                let text = arg_str(args, 0, "the text")?;
                let mine = self
                    .shared
                    .immediate
                    .focus()
                    .is_some_and(|t| t.plugin == self.slot.manifest.id.as_str());
                if !mine {
                    return Err(bad(
                        "text is copied only while one of the plugin's windows has the focus",
                    ));
                }
                if text.len() > COPY_MAX {
                    return Err(bad(format!(
                        "at most {} KiB is copied at once",
                        COPY_MAX >> 10
                    )));
                }
                self.shared.copied.push(text.to_owned());
                Ok(Value::Nil)
            }
            "ui.immediate.release" => {
                let id = arg_u32(args, 0, "the texture's id")?;
                self.slot.immediate_textures.release(id);
                Ok(Value::Nil)
            }
            // A Lua handler is handed an event's bytes as its argument; the compiled plugin's
            // engine answers this itself while it delivers.
            "events.bytes" => Ok(Value::Bytes(Vec::new())),
            "events.subscribe" => {
                let name = arg_str(args, 0, "the event name")?;
                let since = pyreal_plugin_api::schema::events::def(Game::Dereth, name)
                    .map_or(ApiVersion::FIRST_RELEASED, |d| d.since);
                if !self.config.admits(&self.slot.manifest, name, since) {
                    return Err(CallError::Unknown(name.to_owned()));
                }
                if name.starts_with(event::MESSAGES_PREFIX) {
                    self.capability(op, HostCapability::Messages)?;
                    if !crate::messages::is_message_event(name) {
                        return Err(bad(format!(
                            "there is no message {name:?}: a message is named as the opcode table \
                             names it, or by its type (messages.0x02CD), or messages.any"
                        )));
                    }
                } else if !event::is_known(self.slot.manifest.game, name) {
                    return Err(bad(format!(
                        "there is no event {name:?} in this version of the API"
                    )));
                } else if name == "map.clicked" {
                    // Heard only where the host tells the plugins of presses on its map.
                    self.capability(op, HostCapability::MapClicks)?;
                } else if name == "world.picked" {
                    // Heard only where the host has a key for picks in the world.
                    self.capability(op, HostCapability::WorldPicks)?;
                } else if name == "quests.changed" {
                    self.capability(op, HostCapability::Quests)?;
                } else if name == "quests.flags_changed" {
                    self.capability(op, HostCapability::QuestsFlags)?;
                } else if name == "toolbar.changed" {
                    self.capability(op, HostCapability::Toolbar)?;
                } else if name == crate::status::STATUS_CHANGED {
                    self.capability(op, HostCapability::Status)?;
                }
                self.slot.subscriptions.insert(name.to_owned());
                Ok(Value::Nil)
            }
            "events.unsubscribe" => {
                self.slot
                    .subscriptions
                    .remove(arg_str(args, 0, "the event name")?);
                Ok(Value::Nil)
            }
            "chat.print" => {
                let text = arg_str(args, 0, "the text")?;
                let ty = match args.get(1).and_then(Value::as_str) {
                    None => 0,
                    Some(style) => {
                        chat_type(style).ok_or_else(|| bad(format!("no chat style {style:?}")))?
                    }
                };
                if self.prints >= PRINTS_PER_FRAME {
                    return Err(CallError::Failed(format!(
                        "a plugin may print at most {PRINTS_PER_FRAME} lines a frame"
                    )));
                }
                self.prints += 1;
                // A script's line says whose it is.
                let named = self.slot.script.as_deref().map(|s| {
                    format!(
                        "[{}] {}",
                        s.name,
                        crate::shown::one_line(text, crate::shown::LOCAL_LINE)
                    )
                });
                let text = named.as_deref().unwrap_or(text);
                self.shared.note(crate::Note::Printed {
                    plugin: self.slot.manifest.id.to_string(),
                    text: text.to_owned(),
                });
                self.shared.printed.push(ChatMessage {
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                    ty,
                    body: crate::shown::local_line(text, crate::shown::LOCAL_LINE),
                    prefix: None,
                    window: 0,
                    spell_words: false,
                });
                Ok(Value::Nil)
            }
            "chat.hide" => {
                let line = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|i| usize::try_from(i).ok());
                match line {
                    Some(i) if i < self.chat_lines => {
                        if !self.shared.hidden.contains(&i) {
                            self.shared.hidden.push(i);
                        }
                        Ok(Value::Nil)
                    }
                    _ => Err(bad(
                        "chat.hide takes a line of this frame (the event's line field)",
                    )),
                }
            }
            "commands.add" => {
                let name = arg_str(args, 0, "the command name")?.to_ascii_lowercase();
                if name.is_empty()
                    || name.len() > 32
                    || !name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                {
                    return Err(bad(format!(
                        "{name:?} is not a command name (letters, digits, _ and -)"
                    )));
                }
                if name == crate::HOST_VERB || name == crate::scripts::VERB {
                    return Err(bad(format!("/{name} is the host's own command")));
                }
                if BOT_VERBS.contains(&name.as_str()) {
                    return Err(bad(format!("/{name} is reserved for client automation")));
                }
                if let Some(f) = self.frame {
                    if f.is_client_command(&name) {
                        return Err(bad(format!("/{name} is one of the client's own commands")));
                    }
                }
                let me = self.slot.manifest.id.to_string();
                if let Some(owner) = self.shared.verbs.get(&name).filter(|o| **o != me) {
                    // A plugin the player installed comes before a script.
                    if self.slot.script.is_some() || !crate::scripts::is_script(owner) {
                        return Err(bad(format!("/{name} is already claimed by {owner}")));
                    }
                    let taken = (owner.clone(), name.clone());
                    self.shared.verbs_taken.push(taken);
                }
                let mut help = args
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                // The client's own meta runner is held to neither limit.
                if !self.slot.is_runner() {
                    let script = self.slot.script.is_some();
                    let (who, most) = if script {
                        ("a script", crate::scripts::MAX_COMMANDS)
                    } else {
                        ("a plugin", COMMANDS_MAX)
                    };
                    if self.slot.commands.len() >= most && !self.slot.commands.contains_key(&name) {
                        return Err(CallError::Failed(format!(
                            "{who} may have at most {most} commands"
                        )));
                    }
                    if script {
                        help = crate::shown::bounded(&help, crate::scripts::HELP_CHARS);
                    } else if help.chars().nth(HELP_CHARS).is_some() {
                        help = help.chars().take(HELP_CHARS - 1).collect();
                        help.push('\u{2026}');
                    }
                }
                self.slot.commands.insert(name.clone(), help);
                self.shared.verbs.insert(name, me);
                self.shared.verbs_changed = true;
                Ok(Value::Nil)
            }
            "commands.remove" => {
                let name = arg_str(args, 0, "the command name")?.to_ascii_lowercase();
                let me = self.slot.manifest.id.as_str();
                if self.slot.commands.remove(&name).is_some()
                    && self.shared.verbs.get(&name).is_some_and(|o| o == me)
                {
                    self.shared.verbs.remove(&name);
                    self.shared.verbs_changed = true;
                }
                Ok(Value::Nil)
            }
            "task.timer" => {
                let ms = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|m| m.is_finite() && *m >= 0.0)
                    .ok_or_else(|| bad("a timer's delay must be a number of milliseconds"))?;
                let repeat = args.get(1).and_then(Value::as_bool).unwrap_or(false);
                if self.slot.timers.len() >= MAX_TIMERS {
                    return Err(CallError::Failed(format!(
                        "a plugin may have at most {MAX_TIMERS} timers at once"
                    )));
                }
                let ms = if repeat { ms.max(MIN_PERIOD_MS) } else { ms };
                self.shared.next_timer += 1;
                let id = self.shared.next_timer;
                self.slot.timers.insert(
                    id,
                    Timer {
                        due: self.now() + ms / 1000.0,
                        every: repeat.then_some(ms / 1000.0),
                        soon: false,
                    },
                );
                Ok(Value::Int(id))
            }
            // A timer due at once: its event may come in this frame, with the plugins' long work.
            "task.soon" => {
                if self.slot.timers.len() >= MAX_TIMERS {
                    return Err(CallError::Failed(format!(
                        "a plugin may have at most {MAX_TIMERS} timers at once"
                    )));
                }
                self.shared.next_timer += 1;
                let id = self.shared.next_timer;
                self.slot.timers.insert(
                    id,
                    Timer {
                        due: self.now(),
                        every: None,
                        soon: true,
                    },
                );
                Ok(Value::Int(id))
            }
            "task.cancel" => {
                if let Some(id) = args.first().and_then(Value::as_i64) {
                    self.slot.timers.remove(&id);
                }
                Ok(Value::Nil)
            }
            "task.error" => {
                let msg = arg_str(args, 0, "the error")?;
                if self.slot.script.is_some() {
                    self.slot.log(format!("error: {msg}"));
                    return Ok(Value::Nil);
                }
                let line = format!("error in a task: {msg}");
                // Within its lines a frame; past them it is in the log alone.
                if self.prints < PRINTS_PER_FRAME {
                    self.prints += 1;
                    self.shared
                        .tell(&crate::error_line(self.slot, &line, false));
                } else {
                    self.slot.write_log(tracing::Level::WARN, &line);
                }
                self.slot.log(line);
                let now = self.now();
                self.slot.errors.push_back(now);
                Ok(Value::Nil)
            }
            "store.get" => {
                let scope = self.store_scope(args)?;
                let key = arg_str(args, 1, "the store key")?;
                Ok(self
                    .slot
                    .stores
                    .get(&scope)
                    .and_then(|s| s.values.get(key))
                    .cloned()
                    .unwrap_or_default())
            }
            "store.set" => {
                let scope = self.store_scope(args)?;
                let key = arg_str(args, 1, "the store key")?.to_owned();
                let value = args.get(2).cloned().unwrap_or_default();
                let s = self.slot.stores.entry(scope).or_default();
                let old = s
                    .values
                    .get(&key)
                    .map_or(0, |v| crate::slot::entry_size(&key, v));
                let new = if value.is_nil() {
                    0
                } else {
                    crate::slot::entry_size(&key, &value)
                };
                let size = s.size - old + new;
                let quota = self.config.store_quota;
                if size > quota && new > old {
                    return Err(CallError::Failed(format!(
                        "the store is limited to {quota} bytes"
                    )));
                }
                if value.is_nil() {
                    s.values.remove(&key);
                } else {
                    s.values.insert(key, value);
                }
                s.size = size;
                s.dirty = true;
                Ok(Value::Nil)
            }
            "player.get" => self.player_get(arg_str(args, 0, "the field")?),
            "player.int" => {
                let key = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|k| u32::try_from(k).ok())
                    .ok_or_else(|| bad("an integer property's number"))?;
                Ok(Value::from(
                    self.frame(op)?
                        .world
                        .player_qualities()
                        .map(|q| q.inq_int(key)),
                ))
            }
            "object.exists" => {
                let id = arg_id(args, 0)?;
                Ok(Value::Bool(
                    self.frame("game.world:get")?.world.weenie(id).is_some(),
                ))
            }
            "object.get" => {
                let id = arg_id(args, 0)?;
                self.object_get(id, arg_str(args, 1, "the field")?)
            }
            "object.distance" => {
                let id = arg_id(args, 0)?;
                let places = self.frame(op)?.places;
                Ok(match (places.player(), places.object(id)) {
                    (Some(me), Some(at)) => {
                        Value::from((crate::places::distance(&me, &at) * 100.0).round() / 100.0)
                    }
                    _ => Value::Nil,
                })
            }
            "object.int64" | "object.did" | "object.iid" => {
                let id = arg_id(args, 0)?;
                let key = args
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|k| u32::try_from(k).ok())
                    .ok_or_else(|| bad("a property key must be a whole number"))?;
                let w = self.frame(op)?.world;
                Ok(match op {
                    "object.int64" => Value::from(crate::reads::int64(w, id, key)),
                    "object.did" => Value::from(crate::reads::did(w, id, key)),
                    _ => Value::from(crate::reads::iid(w, id, key)),
                })
            }
            "object.health" => {
                let id = arg_id(args, 0)?;
                let f = self.frame(op)?;
                if self.slot.is_runner() {
                    return Ok(crate::reads::health(f.world, f.view, id));
                }
                let mut health = crate::reads::health_now(f.world, f.view, id);
                // A plugin keeps the maximum an appraisal told beside the live health bar.
                if !health.is_nil() && health.get("max").is_nil() {
                    let told = f.world.appraisal.get(id);
                    let max = told.and_then(|a| a.creature_profile.as_ref());
                    if let Some(c) = max.filter(|c| c.max_health > 0) {
                        health = health.with("max", c.max_health);
                    }
                }
                Ok(health)
            }
            "object.int" | "object.float" | "object.string" | "object.bool" => {
                let id = arg_id(args, 0)?;
                let key = args
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|k| u32::try_from(k).ok())
                    .ok_or_else(|| bad("a property key must be a whole number"))?;
                let w = self.frame(op)?.world;
                Ok(match op {
                    "object.int" => Value::from(crate::reads::int(w, id, key)),
                    "object.float" => Value::from(crate::reads::float(w, id, key)),
                    "object.string" => Value::from(crate::reads::string(w, id, key)),
                    _ => Value::from(crate::reads::boolean(w, id, key)),
                })
            }
            "object.appraisal" => {
                let id = arg_id(args, 0)?;
                Ok(crate::reads::appraisal(self.frame(op)?.world, id))
            }
            "object.properties" => {
                let id = arg_id(args, 0)?;
                let only = match args.get(1) {
                    None | Some(Value::Nil) => None,
                    Some(v) => Some(
                        v.as_str()
                            .filter(|t| crate::reads::PROPERTY_TYPES.contains(t))
                            .ok_or_else(|| {
                                bad("a property type is int, int64, float, string, bool, did or iid")
                            })?,
                    ),
                };
                Ok(crate::reads::properties(self.frame(op)?.world, id, only))
            }
            "inventory.items" => {
                if let Some(held) = &self.shared.held_items {
                    return Ok(held.clone());
                }
                let held = Value::List(
                    crate::observe::held_items(self.frame(op)?)
                        .into_keys()
                        .map(Value::from)
                        .collect(),
                );
                self.shared.held_items = Some(held.clone());
                Ok(held)
            }
            "inventory.open_container" => {
                let w = self.frame(op)?.world;
                Ok(Value::from(
                    w.ground_object
                        .filter(|c| w.inventory(*c).is_some())
                        .map(|c| c.0),
                ))
            }
            "inventory.packs" => {
                let f = self.frame(op)?;
                let Some(p) = f.world.player else {
                    return Ok(Value::Nil);
                };
                let pack = |id: ObjectId| {
                    let used = f.view.container_contents(id).len();
                    Value::map()
                        .with("id", id.0)
                        .with(
                            "name",
                            f.world
                                .weenie(id)
                                .map(|w| w.pwd.name.clone())
                                .unwrap_or_default(),
                        )
                        .with("capacity", f.view.items_capacity(id).unwrap_or(0))
                        .with("used", i64::try_from(used).unwrap_or(i64::MAX))
                };
                let mut packs = vec![pack(p)];
                packs.extend(f.view.contained_containers(p).iter().copied().map(pack));
                Ok(Value::List(packs))
            }
            "inventory.free_slots" => {
                let f = self.frame(op)?;
                let Some(p) = f.world.player else {
                    return Ok(Value::Nil);
                };
                let cap = f.view.items_capacity(p).unwrap_or(0);
                let used = i32::try_from(f.view.container_contents(p).len()).unwrap_or(i32::MAX);
                Ok(Value::from(cap.saturating_sub(used).max(0)))
            }
            "quests.list" => {
                self.capability(op, HostCapability::Quests)?;
                Ok(self.frame.map_or(Value::List(Vec::new()), |f| {
                    crate::quests::list(f, &self.shared.quests)
                }))
            }
            "quests.flags" => {
                self.capability(op, HostCapability::QuestsFlags)?;
                Ok(self.shared.quest_flags.value())
            }
            "toolbar.get" => {
                self.capability(op, HostCapability::Toolbar)?;
                Ok(self.frame.map_or(Value::Nil, crate::toolbar::get))
            }
            "bindings.of" => {
                self.capability(op, HostCapability::Bindings)?;
                let me = self.slot.manifest.id.to_string();
                let target = args.first().cloned().unwrap_or(Value::Nil);
                self.shared.bindings.of(&me, &target).map_err(bad)
            }
            "bindings.check" => {
                self.capability(op, HostCapability::Bindings)?;
                let me = self.slot.manifest.id.to_string();
                let target = args.first().cloned().unwrap_or(Value::Nil);
                let token = args
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|t| u64::try_from(t).ok())
                    .ok_or_else(|| bad("bindings.check takes a token from bindings.capture"))?;
                self.shared
                    .bindings
                    .check(&me, &target, token)
                    .map_err(CallError::Failed)
            }
            "quests.get" => {
                self.capability(op, HostCapability::Quests)?;
                let id = arg_u32(args, 0, "the contract's number")?;
                Ok(self.frame.map_or(Value::Nil, |f| {
                    crate::quests::get(f, &self.shared.quests, id)
                }))
            }
            "vendor.info" => {
                let f = self.frame(op)?;
                let shop = f.view.shop();
                if !shop.open {
                    return Ok(Value::Nil);
                }
                let row = |r: &pyreal_client_contract::view::ShopRow| {
                    Value::map()
                        .with("id", r.item.0)
                        .with("name", r.name.as_str())
                        .with("price", r.price)
                        .with("amount", r.amount)
                };
                let rows = |rows: &[pyreal_client_contract::view::ShopRow]| {
                    Value::List(rows.iter().map(row).collect())
                };
                // The vendor's profile and each stock row's description, as the vendor's list gave them.
                let model = &f.world.shop;
                let profile = &model.profile;
                let stock = Value::List(
                    shop.stock
                        .iter()
                        .map(|r| {
                            let row = row(r);
                            let Some(p) = model.stock.iter().find(|p| p.iid == r.item) else {
                                return row;
                            };
                            let d = &p.pwd;
                            row.with("unlimited", p.amount < 0)
                                .with("wcid", d.wcid)
                                .with("icon", d.icon_id)
                                .with("type", d.obj_type)
                                .with("stack", u32::from(d.stack_size.unwrap_or(1)))
                                .with("max_stack", u32::from(d.max_stack_size.unwrap_or(1)))
                                .with("value", d.value.unwrap_or(0))
                                .with("burden", u32::from(d.burden.unwrap_or(0)))
                                .with(
                                    "pack_slot",
                                    pyreal_client_model::World::stock_needs_pack_slot(d),
                                )
                        })
                        .collect(),
                );
                let limit = |v: i32| (v >= 0).then_some(v);
                let currency = model.trade_currency().map(|id| {
                    Value::map()
                        .with("wcid", id.0)
                        .with("name", profile.trade_name.as_str())
                        .with("server_count", profile.trade_num)
                });
                // What the client lets the player spend, by its own rule: the purse in pyreals, else the
                // vendor's count of its currency less what was bought there since its list came.
                let money = match model.trade_currency() {
                    None => model.total_value,
                    Some(_) => f.world.trade_currency_held().unwrap_or(0),
                };
                let name = shop
                    .vendor
                    .and_then(|v| f.world.weenie(v))
                    .map(|w| w.pwd.name.as_str());
                Ok(Value::map()
                    .with("id", shop.vendor.map(|v| v.0))
                    .with("name", name)
                    .with("buy_rate", f64::from(profile.buy_price))
                    .with("sell_rate", f64::from(profile.sell_price))
                    .with("currency", currency)
                    .with("money", money)
                    .with(
                        "buys",
                        Value::map()
                            .with("types", profile.item_types)
                            .with("min_value", limit(profile.min_value))
                            .with("max_value", limit(profile.max_value))
                            .with("magic", profile.magic != 0),
                    )
                    .with("stock", stock)
                    .with("buy_list", rows(&shop.buy_list))
                    .with("sell_list", rows(&shop.sell_list)))
            }
            "trade.info" => {
                let t = self.frame(op)?.view.trade();
                if !t.open {
                    return Ok(Value::Nil);
                }
                let side = |rows: &[pyreal_client_contract::view::TradeRow]| {
                    Value::List(rows.iter().map(|r| Value::from(r.item.0)).collect())
                };
                Ok(Value::map()
                    .with("partner", t.partner.map(|p| p.0))
                    .with("partner_name", t.partner_name.as_str())
                    .with("mine", side(&t.self_rows))
                    .with("theirs", side(&t.partner_rows))
                    .with("accepted", t.accepted)
                    .with("partner_accepted", t.partner_accepted))
            }
            "magic.spell" => {
                let id = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| bad("a spell id must be a whole number"))?;
                Ok(spell_record(self.frame(op)?.view, id))
            }
            "magic.find" => {
                let name = args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("a spell's name must be a string"))?;
                let view = self.frame(op)?.view;
                // Known spells first, each part in id order (the view's order, which the sort keeps).
                let mut ids = view.spells_named(name);
                ids.sort_by_key(|&id| !view.is_spell_known(id));
                Ok(Value::List(
                    ids.into_iter()
                        .map(|id| spell_record(view, id))
                        .filter(|v| !matches!(v, Value::Nil))
                        .collect(),
                ))
            }
            "magic.known" => {
                // The book itself (the character's qualities), each spell looked up in the table;
                // a page of it when asked (a character can know thousands).
                let whole = |i: usize| {
                    args.get(i)
                        .filter(|v| !matches!(v, Value::Nil))
                        .map(|v| {
                            v.as_i64()
                                .and_then(|n| usize::try_from(n).ok())
                                .ok_or_else(|| bad("from and count must be whole numbers"))
                        })
                        .transpose()
                };
                let from = whole(0)?.unwrap_or(1).max(1);
                let count = whole(1)?.unwrap_or(usize::MAX);
                let f = self.frame(op)?;
                let mut ids: Vec<u32> = f
                    .world
                    .player_qualities()
                    .and_then(|q| q.spell_book.as_ref())
                    .map(|b| b.keys().copied().collect())
                    .unwrap_or_default();
                ids.sort_unstable();
                Ok(Value::List(
                    ids.into_iter()
                        // A page's rows only are built: the ones before it are only counted.
                        .filter(|id| f.view.has_spell(*id))
                        .skip(from - 1)
                        .take(count)
                        .filter_map(|id| f.view.spell(id))
                        .map(|s| {
                            Value::map()
                                .with("id", s.id)
                                .with("name", s.name.as_str())
                                .with("school", s.school)
                                .with("level", s.level)
                                .with("category", f.view.spell_category(s.id))
                                .with("difficulty", f.view.spell_cost(s.id).map(|c| c.0))
                                .with("mana", f.view.spell_cost(s.id).map(|c| c.1))
                        })
                        .collect(),
                ))
            }
            "files.package" => {
                let path = arg_str(args, 0, "the file's path")?;
                Ok(Value::from(self.slot.package.text(path)))
            }
            "files.package_list" => Ok(Value::List(
                self.slot
                    .package
                    .files
                    .keys()
                    .map(|k| Value::from(k.as_str()))
                    .collect(),
            )),
            "act.request" => {
                let name = arg_str(args, 0, "the action")?.to_owned();
                let since = pyreal_plugin_api::schema::action_since(&name);
                if !self.config.admits(&self.slot.manifest, &name, since) {
                    return Err(CallError::Unknown(name));
                }
                if let Some(action) = self.config.unavailable.iter().find(|a| **a == name) {
                    let me = self.slot.manifest.id.to_string();
                    return Ok(Value::Int(self.shared.actions.refuse(
                        &me,
                        action,
                        "unavailable",
                    )));
                }
                if let Some((action, why)) =
                    self.config.unavailable_now.iter().find(|(a, _)| *a == name)
                {
                    let me = self.slot.manifest.id.to_string();
                    return Ok(Value::Int(self.shared.actions.refuse(
                        &me,
                        action,
                        &format!("unavailable ({why})"),
                    )));
                }
                let a = args.get(1).cloned().unwrap_or_else(Value::map);
                if name.starts_with("nav.") {
                    return self.nav(&name, &a);
                }
                if name.starts_with("session.") {
                    return self.session_op(&name, &a);
                }
                if name == "net.fetch" {
                    return self.net_fetch(&a);
                }
                if name == "combat.stop" {
                    return self.combat_stop();
                }
                if name == "services.call" {
                    return self.services_call(&a);
                }
                if name == "files.import" {
                    return self.files_import(&a);
                }
                if let Some(kind) = ["bindings.capture", "bindings.bind", "bindings.unbind"]
                    .into_iter()
                    .find(|k| *k == name)
                {
                    return self.bindings_request(kind, &a);
                }
                if name == "craft.recipes" {
                    self.capability(&name, HostCapability::CraftRecipes)?;
                }
                if name == "quests.abandon" {
                    return self.abandon_contract(&a);
                }
                if name == "quests.refresh_flags" {
                    return self.refresh_flags();
                }
                // A use or a cast right after a move's arrival is made standing.
                self.shared.nav.act_instead(self.slot.manifest.id.as_str());
                self.act(&name, &a)
            }
            "nav.owner" => Ok(Value::from(self.shared.nav.owner().map(str::to_owned))),
            "nav.sight" => self.sight(args),
            "nav.sights" => self.sights(args),
            "nav.ray" => self.ray(args),
            "nav.shot" => self.shot(args),
            "nav.walkable" => self.walkable(args),
            "nav.stand" => self.stand(args),
            "nav.journey" => Ok(self
                .frame
                .and_then(|f| f.travel.trip.as_ref())
                .filter(|_| self.shared.nav.owner() == Some(self.slot.manifest.id.as_str()))
                .map_or(Value::Nil, trip_value)),
            "nav.show_journey" => {
                let on = args
                    .first()
                    .and_then(Value::as_bool)
                    .ok_or_else(|| bad("nav.show_journey takes true or false"))?;
                let me = self.slot.manifest.id.to_string();
                Ok(Value::Bool(self.shared.nav.show_journey(&me, on)))
            }
            "nav.search" => {
                let text = args.first().and_then(Value::as_str).unwrap_or("");
                let opts = args.get(1).cloned().unwrap_or(Value::Nil);
                let filter = self.list_filter(std::slice::from_ref(&opts))?;
                let flag = |k: &str| match opts.get(k) {
                    Value::Nil => Ok(true),
                    v => v
                        .as_bool()
                        .ok_or_else(|| bad(format!("a search's {k} is true or false"))),
                };
                let query = crate::search::Query {
                    words: crate::search::query_words(text),
                    kinds: filter.kinds.clone(),
                    portals: flag("portals")?,
                    places: flag("places")?,
                    near: filter
                        .near
                        .or_else(|| self.frame.and_then(|f| f.places.player())),
                    within: filter.within,
                    limit: filter.limit.unwrap_or(SEARCH_LIMIT),
                };
                let frame = self.frame;
                let stores = crate::search::Stores {
                    portals: frame.and_then(|f| f.travel_store),
                    places: frame.and_then(|f| f.world_places),
                    map: frame.and_then(|f| f.map_places),
                };
                let found = self.shared.index.of(&stores).search(&query);
                let items: Vec<Value> = found
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(k, src)| {
                        let (entry, list) = match *src {
                            crate::search::Src::Portal(i) => (
                                Entry::Portal(stores.portals?.portals().get(i as usize)?),
                                "portal",
                            ),
                            crate::search::Src::Map(i) => {
                                let p = stores.map?.get(i as usize)?;
                                let at = crate::places::from_map(p.ns, p.ew, 0.0)?;
                                (Entry::MapPlace(p, at), "place")
                            }
                            crate::search::Src::Place(i) => (
                                Entry::Place(stores.places?.places().get(i as usize)?),
                                "place",
                            ),
                            crate::search::Src::Town(m, i) => (
                                Entry::Town(
                                    stores.map?.get(m as usize)?,
                                    stores.places?.places().get(i as usize)?,
                                ),
                                "place",
                            ),
                        };
                        let item = entry.value().with("list", list);
                        Some(match found.far.get(k) {
                            Some(&far) => item.with("far", f64::from(far)),
                            None => item,
                        })
                    })
                    .collect();
                let answer = Value::map()
                    .with("total", i64::try_from(found.total).unwrap_or(i64::MAX))
                    .with("items", Value::List(items));
                Ok(match &found.from {
                    Some(from) => answer.with("from", crate::places::to_value(from)),
                    None => answer,
                })
            }
            "nav.knowledge" => {
                // How many portals and places the client knows of this world, by where each was
                // learned: what a search has to go on.
                let frame = self.frame;
                let mut portals: BTreeMap<&str, i64> = BTreeMap::new();
                for e in frame
                    .and_then(|f| f.travel_store)
                    .map_or(&[][..], |s| s.portals())
                    .iter()
                    .filter(|e| e.retired.is_none())
                {
                    *portals.entry(e.source.word()).or_default() += 1;
                }
                let mut places: BTreeMap<&str, i64> = BTreeMap::new();
                if let Some(m) = frame.and_then(|f| f.map_places) {
                    *places.entry("data").or_default() +=
                        i64::try_from(m.len()).unwrap_or(i64::MAX);
                }
                for p in frame
                    .and_then(|f| f.world_places)
                    .map_or(&[][..], |s| s.places())
                    .iter()
                    .filter(|p| !crate::places::lever(p.kind))
                {
                    *places.entry(p.source.word()).or_default() += 1;
                }
                let map = |m: BTreeMap<&str, i64>| {
                    m.into_iter().fold(Value::map(), |v, (k, n)| v.with(k, n))
                };
                Ok(Value::map()
                    .with("portals", map(portals))
                    .with("places", map(places)))
            }
            "nav.known_portals" => {
                let filter = self.list_page(args)?;
                let list = self
                    .frame
                    .and_then(|f| f.travel_store)
                    .map_or_else(Vec::new, portals_value);
                Ok(filter.apply(list))
            }
            "nav.known_places" => {
                let filter = self.list_page(args)?;
                let map = self.frame.and_then(|f| f.map_places).unwrap_or_default();
                let store = self.frame.and_then(|f| f.world_places);
                // A town the map marks and the world's record keeps too is listed once.
                let same = crate::places::same_towns(map, store);
                let mut list = map_places_value(map, store, &same);
                if let Some(store) = store {
                    list.extend(places_value(store, &same));
                }
                Ok(filter.apply(list))
            }
            "nav.recalls" => {
                let character = self.character_name();
                Ok(self
                    .frame
                    .and_then(|f| f.travel_store)
                    .map_or_else(|| Value::List(Vec::new()), |s| recalls_value(s, &character)))
            }
            "meta.parse" => {
                // A `.met`, or a meta as Metaf text (`.af`).
                let text = arg_str(args, 0, "the meta's text")?;
                if crate::automation::files::metaf::is_metaf(text) {
                    crate::automation::files::metaf::parse(text)
                } else {
                    crate::metfile::parse(text)
                }
                .map_err(CallError::Failed)
            }
            "files.data" => {
                let path = arg_str(args, 0, "the file's path")?;
                if !pyreal_plugin_api::manifest::is_package_path(path) {
                    return Err(bad(format!(
                        "{path:?} is not a path inside the data folder"
                    )));
                }
                if path
                    .split('/')
                    .any(crate::automation::dun_routes::reserved_on_windows)
                {
                    return Ok(Value::Nil);
                }
                let id = self.slot.folder();
                Ok(self.files.read(&id, path).map_or(Value::Nil, |b| {
                    Value::from(String::from_utf8_lossy(&b).into_owned())
                }))
            }
            "files.data_list" => {
                let id = self.slot.folder();
                let mut list = self.files.list(&id);
                list.sort();
                Ok(Value::List(list.into_iter().map(Value::from).collect()))
            }
            "files.publish_data" => {
                let path = arg_str(args, 0, "the path")?;
                let text = arg_str(args, 1, "the snapshot")?;
                check_data_path(path)?;
                pyreal_plugin_api::engine::check_publication(path, text)?;
                let id = self.slot.folder();
                self.files
                    .publish(&id, path, text.as_bytes(), self.slot.folder_limit())
                    .map(Value::Bool)
                    .map_err(CallError::Failed)
            }
            "files.save_data" => {
                let path = arg_str(args, 0, "the file's path")?;
                let text = arg_str(args, 1, "the file's text")?;
                check_data_path(path)?;
                if text.len() > DATA_FILE_MAX {
                    return Err(CallError::Failed(format!(
                        "a data file is at most {DATA_FILE_MAX} bytes"
                    )));
                }
                let id = self.slot.folder();
                self.files
                    .check_room(&id, path, text.len(), self.slot.folder_limit())
                    .map_err(CallError::Failed)?;
                self.files
                    .write(&id, path, text.as_bytes())
                    .map(|()| Value::Bool(true))
                    .map_err(CallError::Failed)
            }
            "profile.usd" => crate::usdfile::parse(arg_str(args, 0, "the profile's text")?)
                .map_err(CallError::Failed),
            "text.match" => {
                let pattern = arg_str(args, 0, "the pattern")?;
                let text = arg_str(args, 1, "the text")?;
                let ignore_case = args.get(2).and_then(Value::as_bool).unwrap_or(false);
                let re = self
                    .slot
                    .patterns
                    .get(pattern, ignore_case)
                    .map_err(CallError::Failed)?;
                Ok(crate::pattern::first_match(re, text))
            }
            "nav.parse" => crate::navfile::parse(arg_str(args, 0, "the route's text")?)
                .map_err(CallError::Failed),
            "chat.send" => {
                let text = arg_str(args, 0, "the line")?.trim().to_owned();
                if !pyreal_plugin_api::pace::chat_line_fits(&text) {
                    return Err(bad("a chat line is one line of at most 400 characters"));
                }
                // The verb as the client will read it: after the line is narrowed to the host's
                // code page (where a full-width `／` is a `/`) and with its trailing commas gone.
                let default = pyreal_client_model::HostText::default();
                let conversion = self
                    .frame
                    .map_or(&*default, |f| &*f.world.chat.text_conversion);
                let Some(sent) =
                    pyreal_client_runtime::frame_hook::submitted_line(conversion, &text)
                else {
                    return Err(bad("the line has characters the client cannot send"));
                };
                let verb = pyreal_client_runtime::frame_hook::command_verb(&sent);
                if self.slot.script.is_some() {
                    let fallback;
                    let table = match self.frame {
                        Some(f) => f.commands_table,
                        None => {
                            fallback = CommandInterp::new();
                            &fallback
                        }
                    };
                    let class = rules::line(table, verb.as_ref().map(|(v, a)| (v.as_str(), *a)));
                    self.script_may(class, "chat.send")?;
                }
                if let Some((verb, args)) = verb {
                    if verb == crate::scripts::VERB {
                        return Err(bad("/lua is the player's own command"));
                    }
                    if verb == crate::HOST_VERB || self.shared.verbs.contains_key(&verb) {
                        return Err(bad(format!(
                            "/{verb} is a plugin's command; call it directly"
                        )));
                    }
                    if FILE_VERBS.contains(&verb.as_str()) {
                        return Err(bad(format!("/{verb} opens a file, which a plugin may not")));
                    }
                    if BOT_VERBS.contains(&verb.as_str()) {
                        return Err(bad(format!(
                            "/{verb} is a bot's command word, never sent to the world"
                        )));
                    }
                    let fallback;
                    let table = match self.frame {
                        Some(f) => f.commands_table,
                        None => {
                            fallback = CommandInterp::new();
                            &fallback
                        }
                    };
                    match sent_job(table, &verb, args) {
                        SentJob::Open => {}
                        SentJob::Domain(d) if self.world_allows(d) => {}
                        SentJob::Domain(d) => {
                            return Err(CallError::Failed(format!(
                                "denied_by_world: /{verb} is a {} action this world does not allow now",
                                d.name()
                            )));
                        }
                        SentJob::Access if self.slot.is_runner() => {}
                        SentJob::Gesture | SentJob::Access
                            if self.slot.activation_until >= self.now() => {}
                        SentJob::Gesture | SentJob::Access => {
                            return Err(CallError::Failed(format!(
                                "/{verb} can only follow the player's click or command"
                            )));
                        }
                    }
                }
                self.chat_turn()?;
                // A line right after a move's arrival may be a recall's command: said standing.
                self.shared.nav.act_instead(self.slot.manifest.id.as_str());
                self.shared.chat_out.push(text);
                Ok(Value::Nil)
            }
            "session.info" => {
                let mut info = crate::session::info(self.frame(op)?);
                if !self.slot.knows_account() {
                    crate::session::withhold_account(&mut info);
                }
                Ok(info)
            }
            "peers.send" => self.peers_send(args),
            "overlay.add" => self.overlay_add(args),
            "overlay.batch" => {
                self.capability("draw.batch", HostCapability::OverlayWorld)?;
                // The player's place frames a point given as { x, y, z }; a plugin loading outside
                // the game may still draw at places on the map or in a cell.
                let frame = self.frame.and_then(|f| f.places.player());
                self.slot.batch = crate::batch::Batch::from_value(
                    args.first().unwrap_or(&Value::Nil),
                    frame.as_ref(),
                )?
                .map(std::sync::Arc::new);
                Ok(Value::Nil)
            }
            "overlay.remove" => {
                let id = args
                    .first()
                    .and_then(Value::as_i64)
                    .ok_or_else(|| bad("a marker's id"))?;
                Ok(Value::Bool(self.slot.markers.remove(&id).is_some()))
            }
            "overlay.clear" => {
                let kind = match args.first().and_then(Value::as_str) {
                    None => None,
                    Some(k) => Some(
                        crate::overlay::Kind::parse(k)
                            .ok_or_else(|| bad("a marker is world, radar, map or arrow"))?,
                    ),
                };
                self.slot
                    .markers
                    .retain(|_, m| kind.is_some_and(|k| m.kind != k));
                // The batch is shapes too.
                if kind.is_none_or(|k| k == crate::overlay::Kind::Shape) {
                    self.slot.batch = None;
                }
                Ok(Value::Nil)
            }
            "policy.info" => {
                let p = &self.config.policy;
                let mut all = Value::map();
                for d in pyreal_plugin_api::AutoDomain::ALL {
                    all = all.with(d.name(), p.rule(d).name());
                }
                Ok(Value::map()
                    .with("published", p.published)
                    .with("rules", all.with("session", p.session.name()))
                    .with("peers_local", p.peers_local)
                    .with("notes", p.notes.clone()))
            }
            "loot.load" => {
                let text = arg_str(args, 0, "the profile's text")?;
                let p = crate::loot::Profile::read(text)
                    .map_err(|e| CallError::Failed(e.to_string()))?;
                if self.slot.loot_profiles.len() >= 64 {
                    return Err(CallError::Failed(
                        "a plugin may read at most 64 loot profiles".into(),
                    ));
                }
                self.slot.loot_profiles.push(p);
                Ok(Value::Int(
                    i64::try_from(self.slot.loot_profiles.len() - 1).unwrap_or(0),
                ))
            }
            "loot.rules" => {
                let p = self.loot_profile(args)?;
                Ok(Value::List(
                    p.rules
                        .iter()
                        .map(|r| {
                            let mut v = Value::map()
                                .with("name", r.name.as_str())
                                .with("action", r.action.name())
                                .with(
                                    "conditions",
                                    r.conditions()
                                        .into_iter()
                                        .map(Value::from)
                                        .collect::<Vec<_>>(),
                                );
                            if let crate::loot::LootAction::KeepUpTo(n) = r.action {
                                v = v.with("count", i64::from(n));
                            }
                            v
                        })
                        .collect(),
                ))
            }
            "loot.salvage_combine" => {
                let p = self.loot_profile(args)?;
                let ranges = |rs: &[crate::loot::WorkRange]| {
                    Value::List(
                        rs.iter()
                            .map(|(a, b)| Value::List(vec![Value::Int(*a), Value::Int(*b)]))
                            .collect(),
                    )
                };
                Ok(p.salvage_combine.as_ref().map_or(Value::Nil, |s| {
                    Value::map().with("default", ranges(&s.default)).with(
                        "materials",
                        Value::List(
                            s.materials
                                .iter()
                                .map(|(m, rs)| {
                                    Value::map().with("material", *m).with("ranges", ranges(rs))
                                })
                                .collect(),
                        ),
                    )
                }))
            }
            "loot.classify" | "loot.needs_appraisal" => {
                let item = arg_id(args, 1)?;
                let f = self.frame(op)?;
                let ch = self.loot_character(f, item);
                let p = self.loot_profile(args)?;
                if op == "loot.needs_appraisal" {
                    return Ok(Value::Bool(p.needs_appraisal(f.world, &ch, item)));
                }
                Ok(p.classify(f.world, &ch, item).map_or(Value::Nil, |r| {
                    let v = Value::map()
                        .with("name", r.name.as_str())
                        .with("action", r.action.name())
                        .with(
                            "keep",
                            matches!(
                                r.action,
                                crate::loot::LootAction::Keep
                                    | crate::loot::LootAction::KeepUpTo(_)
                            ),
                        );
                    match r.action {
                        crate::loot::LootAction::KeepUpTo(n) => v.with("count", n),
                        _ => v,
                    }
                }))
            }
            "permissions.activation" => {
                let now = self.now();
                Ok(Value::from((self.slot.activation_until - now).max(0.0)))
            }
            "world.find" => self.world_find(args.first().unwrap_or(&Value::Nil)),
            "world.selection" => Ok(Value::from(
                self.frame("game.selection")?.world.selected.map(|s| s.0),
            )),
            "world.light_floor" => {
                self.capability(op, HostCapability::WorldLight)?;
                let floor = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|f| u32::try_from(f).ok())
                    .filter(|f| *f <= 0x00FF_FFFF)
                    .ok_or_else(|| bad("a light floor is a color 0xRRGGBB, from 0 to 0xFFFFFF"))?;
                // One floor for every plugin: the last one set stands, and 0 takes it away.
                self.shared.light_floor =
                    (floor != 0).then(|| (self.slot.manifest.id.to_string(), floor));
                Ok(Value::Nil)
            }
            "audio.play" => self.audio_play(op, args),
            "world.light" => {
                self.capability(op, HostCapability::WorldLight)?;
                let floor = self.shared.light_floor.as_ref().map_or(0, |(_, f)| *f);
                Ok(self.frame.and_then(|f| f.light).map_or(Value::Nil, |l| {
                    Value::map()
                        .with("ambient", i64::from(l.ambient))
                        .with("without_floor", i64::from(l.without_floor))
                        .with("floor", i64::from(floor))
                }))
            }
            "ui.window" | "ui.hud" => {
                let (cap, kind) = if op == "ui.hud" {
                    (HostCapability::UiHud, pyreal_plugin_api::NodeKind::Hud)
                } else {
                    (
                        HostCapability::UiWindow,
                        pyreal_plugin_api::NodeKind::Window,
                    )
                };
                if !self.config.capabilities.contains(&cap) {
                    return Err(CallError::Failed(format!("this host has no {cap} ({op})")));
                }
                let tree = UiNode::window_from_value(args.first().unwrap_or(&Value::Nil))
                    .map_err(|e| bad(e.to_string()))?;
                if tree.kind != kind {
                    return Err(bad(format!("{op} declares a {}", kind.name())));
                }
                let id = tree.id.clone().unwrap_or_default();
                if self.slot.windows.len() >= 32 && !self.slot.windows.contains_key(&id) {
                    return Err(CallError::Failed(
                        "a plugin may declare at most 32 windows".into(),
                    ));
                }
                let revision = self.slot.windows.get(&id).map_or(1, |w| w.revision + 1);
                // A size the player gave the window stays, this session or a remembered one.
                let size = self.slot.windows.get(&id).and_then(|w| w.size).or_else(|| {
                    let v = self
                        .shared
                        .layout
                        .get(&format!("size/{}/{id}", self.slot.manifest.id))?;
                    Some((v.get("width").as_i64()?, v.get("height").as_i64()?))
                });
                let size = size
                    .filter(|_| tree.props.get("resizable").and_then(Value::as_bool) == Some(true));
                // Rolled up by the player it stays so, this session or a remembered one, while
                // the window offers its minimize button.
                let minimized = self.slot.windows.get(&id).map_or_else(
                    || {
                        self.shared
                            .layout
                            .get(&format!("minimized/{}/{id}", self.slot.manifest.id))
                            .and_then(Value::as_bool)
                            == Some(true)
                    },
                    |w| w.minimized,
                ) && tree.props.get("minimize").and_then(Value::as_bool)
                    == Some(true);
                // A window opens only when the player asks. Declared again, it stays open or
                // closed as it was (open while answering the player); declared anew, it is closed
                // unless the plugin is answering the player, or the player had it open when the
                // plugin was reloaded.
                let was = self.slot.windows.get(&id).map(|w| (w.open, w.by_player));
                let reopened = was.is_none() && self.slot.reopen.remove(&id);
                let (open, by_player) = match was {
                    Some((true, by_player)) => (true, by_player),
                    _ => {
                        // A multi-window plugin can refresh its editors in response to a
                        // click without opening every one the player closed.
                        let auto_open =
                            tree.props.get("auto_open").and_then(Value::as_bool) != Some(false);
                        let open = (self.shared.answering && auto_open) || reopened;
                        (open, open)
                    }
                };
                self.slot.windows.insert(
                    id,
                    Window {
                        tree,
                        open,
                        revision,
                        size,
                        by_player,
                        minimized,
                    },
                );
                Ok(Value::Nil)
            }
            "services.offer" => {
                let name = arg_str(args, 0, "the service's name")?;
                crate::services::check_name(name).map_err(bad)?;
                let allow = match args.get(1) {
                    None | Some(Value::Nil) => None,
                    Some(v) => Some(
                        v.as_list()
                            .ok_or_else(|| bad("allow is a list of plugin ids"))?
                            .iter()
                            .map(|p| {
                                p.as_str()
                                    .map(str::to_owned)
                                    .ok_or_else(|| bad("allow is a list of plugin ids"))
                            })
                            .collect::<Result<_, _>>()?,
                    ),
                };
                if !self.slot.services.contains_key(name)
                    && self.slot.services.len() >= crate::services::MAX_SERVICES
                {
                    return Err(CallError::Failed(format!(
                        "a plugin may offer at most {} services",
                        crate::services::MAX_SERVICES
                    )));
                }
                self.slot.services.insert(name.to_owned(), allow);
                Ok(Value::Nil)
            }
            "services.withdraw" => {
                self.slot
                    .services
                    .remove(arg_str(args, 0, "the service's name")?);
                Ok(Value::Nil)
            }
            "services.reply" => {
                let id = args
                    .first()
                    .and_then(Value::as_i64)
                    .ok_or_else(|| bad("a reply names its call's id"))?;
                let me = self.slot.manifest.id.to_string();
                let Some(p) = self.shared.service_pending.get(&id) else {
                    return Ok(Value::Bool(false));
                };
                if p.provider != me {
                    return Err(bad("a plugin answers only the calls made to it"));
                }
                let p = self.shared.service_pending.remove(&id).expect("just found");
                let result = match args.get(2).and_then(Value::as_str) {
                    Some(err) => Err(format!("{}: {err}", p.provider)),
                    None => {
                        let v = args.get(1).cloned().unwrap_or_default();
                        if v.to_json().len() > crate::services::MAX_PAYLOAD {
                            Err("the answer is over the size a service may answer".to_owned())
                        } else {
                            Ok(v)
                        }
                    }
                };
                self.shared.actions.settle_later(crate::actions::Settled {
                    plugin: p.caller,
                    id,
                    action: "services.call",
                    result,
                });
                Ok(Value::Bool(true))
            }
            "data.landblock" | "data.cell" => {
                self.capability(op, HostCapability::GameData)?;
                let id = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or_else(|| bad("a landblock or cell id"))?;
                let now = self.now();
                let answer = if op == "data.landblock" {
                    crate::gamedata::landblock_now(self.data, id, now)
                } else {
                    crate::gamedata::cell_now(self.data, id, now)
                };
                // A record still being read: the plugin asks again.
                answer.map_err(|_| CallError::Pending)
            }
            "retail_ui.set" | "retail_ui.reset" => {
                self.capability(op, HostCapability::RetailUi)?;
                let panel = arg_str(args, 0, "the panel")?;
                if !RETAIL_PANELS.contains(&panel) {
                    return Err(bad(format!("the panels are {}", RETAIL_PANELS.join(", "))));
                }
                let me = self.slot.manifest.id.to_string();
                if op == "retail_ui.reset" {
                    if self
                        .shared
                        .retail_ui
                        .get(panel)
                        .is_some_and(|(p, ..)| *p == me)
                    {
                        self.shared.retail_ui.remove(panel);
                    }
                    return Ok(Value::Nil);
                }
                let v = args.get(1).cloned().unwrap_or_default();
                let hidden = v.get("hidden").as_bool();
                let at = match (v.get("x").as_i64(), v.get("y").as_i64()) {
                    (Some(x), Some(y)) => Some((x, y)),
                    (None, None) => None,
                    _ => return Err(bad("a panel's place is both x and y")),
                };
                self.shared
                    .retail_ui
                    .insert(panel.to_owned(), (me, hidden, at));
                Ok(Value::Nil)
            }
            "retail_ui.open" | "retail_ui.close" => {
                self.capability(op, HostCapability::RetailUi)?;
                let page = arg_str(args, 0, "the page")?;
                if !RETAIL_PAGES.contains(&page) {
                    return Err(bad(format!("the pages are {}", RETAIL_PAGES.join(", "))));
                }
                let open = op == "retail_ui.open";
                // Opening one of the game's windows is a change the player sees: theirs to ask for.
                if open && self.slot.activation_until < self.now() {
                    return Err(CallError::Failed(
                        "retail_ui.open can only follow the player's click or command".into(),
                    ));
                }
                if !self.shared.retail_pages.contains_key(page) {
                    return Ok(Value::from(false));
                }
                self.shared.page_requests.push((page.to_owned(), open));
                Ok(Value::from(true))
            }
            "ui.drag" => {
                self.capability(op, HostCapability::UiDrag)?;
                let object = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|i| u32::try_from(i).ok())
                    .filter(|i| *i != 0)
                    .ok_or_else(|| bad("an object id"))?;
                let me = self.slot.manifest.id.to_string();
                // The player's press on one of the plugin's own windows is what starts it.
                if self.shared.immediate.held().is_none_or(|t| t.plugin != me) {
                    return Err(CallError::Failed(
                        "ui.drag can only follow a press on the plugin's own window".into(),
                    ));
                }
                self.shared.drag_requests.push((me.clone(), object));
                self.shared.dragged_by.insert(object, me);
                Ok(Value::Nil)
            }
            "retail_ui.pages" => {
                self.capability(op, HostCapability::RetailUi)?;
                let mut m = Value::map();
                for (page, open) in &self.shared.retail_pages {
                    m = m.with(page, *open);
                }
                Ok(m)
            }
            "status.publish" | "status.read" | "status.read_all" | "status.subscribe"
            | "status.unsubscribe" => self.status(op, args),
            "services.list" => {
                let me = self.slot.manifest.id.to_string();
                Ok(Value::List(
                    self.shared
                        .service_index
                        .iter()
                        .filter(|(p, _, allow)| {
                            *p != me && allow.as_ref().is_none_or(|a| a.contains(&me))
                        })
                        .map(|(p, s, _)| {
                            Value::map()
                                .with("plugin", p.as_str())
                                .with("service", s.as_str())
                        })
                        .collect(),
                ))
            }
            "ui.camera" => {
                self.capability(op, HostCapability::UiCamera)?;
                if !self.slot.has(Permission::UiCamera) {
                    return Err(CallError::Failed(
                        "ui.camera needs the ui.camera permission named in the plugin's manifest"
                            .into(),
                    ));
                }
                let name = arg_str(args, 0, "the camera control")?;
                let key = CameraKey::parse(name).ok_or_else(|| {
                    bad(format!(
                        "there is no camera control {name:?}: default, turn_left, turn_right, \
                         raise, lower, closer, farther or first_person"
                    ))
                })?;
                let pressed = args
                    .get(1)
                    .and_then(Value::as_bool)
                    .ok_or_else(|| bad("ui.camera's pressed is true or false"))?;
                let held = self
                    .shared
                    .camera_held
                    .entry(self.slot.manifest.id.to_string())
                    .or_default();
                // A press of a control held already, or a let go of one not held, changes nothing.
                let changes = if !key.held() {
                    pressed
                } else if pressed {
                    held.insert(key)
                } else {
                    held.remove(&key)
                };
                if changes {
                    self.shared.camera_out.push((key, pressed));
                }
                Ok(Value::Nil)
            }
            "ui.toast" => {
                self.capability(op, HostCapability::UiHud)?;
                let text = arg_str(args, 0, "the toast's text")?;
                if text.is_empty() || text.len() > 200 || text.contains(['\n', '\r']) {
                    return Err(bad("a toast is one line of at most 200 characters"));
                }
                let secs = args
                    .get(1)
                    .and_then(Value::as_f64)
                    .unwrap_or(5.0)
                    .clamp(1.0, TOAST_MAX_SECS);
                let name = self.slot.manifest.name.clone();
                let now = self.now();
                let mine: Vec<usize> = self
                    .shared
                    .toasts
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.0 == name)
                    .map(|(i, _)| i)
                    .collect();
                // A plugin's oldest toast gives way to its newest.
                if mine.len() >= TOASTS_PER_PLUGIN {
                    self.shared.toasts.remove(mine[0]);
                }
                self.shared.toasts.push((name, text.to_owned(), now + secs));
                self.shared.toasts_changed = true;
                Ok(Value::Nil)
            }
            "ui.status" => {
                let s = arg_str(args, 0, "the status")?;
                if !["running", "paused", "idle"].contains(&s) {
                    return Err(bad(format!(
                        "a plugin's status is running, paused or idle, not {s:?}"
                    )));
                }
                self.slot.bar_state = s.to_owned();
                Ok(Value::Nil)
            }
            "ui.get" => {
                let w = self.window_mut(args)?;
                let node = arg_str(args, 1, "the node id")?;
                let prop = arg_str(args, 2, "the property")?;
                let n = w
                    .tree
                    .find(node)
                    .ok_or_else(|| bad(format!("no node {node:?}")))?;
                Ok(match prop {
                    "id" => Value::from(node),
                    "kind" => Value::from(n.kind.name()),
                    _ => n.props.get(prop).cloned().unwrap_or_default(),
                })
            }
            "ui.set" => {
                let node = arg_str(args, 1, "the node id")?.to_owned();
                let prop = arg_str(args, 2, "the property")?.to_owned();
                let value = args.get(3).cloned().unwrap_or_default();
                let w = self.window_mut(args)?;
                w.tree
                    .set_prop(&node, &prop, value)
                    .map_err(|e| bad(e.to_string()))?;
                w.revision += 1;
                Ok(Value::Nil)
            }
            "ui.close" | "ui.show" => {
                let open = op == "ui.show";
                let answering = self.shared.answering;
                let w = self.window_mut(args)?;
                // A window opens only when the player asks: shown of the plugin's own accord (as
                // it loads, on a timer, on a game event), it stays closed.
                if w.open != open && (answering || !open) {
                    w.open = open;
                    w.by_player = open;
                    w.revision += 1;
                }
                Ok(Value::Nil)
            }
            op if op.starts_with("automation.") => self.automation(op, args),
            "permissions.has" => {
                let name = arg_str(args, 0, "the permission")?;
                let p = Permission::parse(name)
                    .ok_or_else(|| bad(format!("no permission {name:?}")))?;
                Ok(Value::Bool(self.slot.has(p)))
            }
            "host.info" => Ok(Value::map()
                .with("api", self.config.api.to_string())
                .with("messages", event::MESSAGES_VERSION)
                .with("name", self.config.name.as_str())
                .with("version", self.config.version.as_str())
                .with("capabilities", self.config.backings())),
            "host.has" => {
                let name = arg_str(args, 0, "the capability")?;
                // A capability newer than the contract the plugin declares is there for it only
                // when its manifest lists it.
                Ok(Value::Bool(HostCapability::parse(name).is_some_and(|c| {
                    self.config.capabilities.contains(&c)
                        && self.config.admits(&self.slot.manifest, name, c.since())
                })))
            }
            "time.clock" => Ok(Value::Num(self.now() - self.slot.loaded_at)),
            "time.unix" => Ok(Value::Int(
                self.frame.map_or(0, |f| f.world.scroll.now_unix),
            )),
            _ => Err(CallError::Unknown(op.to_owned())),
        }
    }

    fn console(&mut self, line: &str) {
        self.slot.log(line);
        if self.slot.script.is_some() {
            return;
        }
        // Told in the chat under the plugin's name, within its lines a frame; past them it is in
        // the log alone.
        if self.prints < PRINTS_PER_FRAME {
            self.prints += 1;
            self.shared
                .printed
                .push(crate::printed_line(&self.slot.manifest, line));
        } else {
            self.slot.write_log(tracing::Level::INFO, line);
        }
    }

    fn note(&mut self, line: &str) {
        self.slot.log(line);
    }

    fn module_source(&mut self, name: &str) -> Option<String> {
        self.slot.package.module(name)
    }
}

/// A recall a plugin named: `"lifestone"`, `"marketplace"`, or a recall spell's id.
/// Spell `id` of the view's spell table, as `magic.spell` answers it; nil when the table has no
/// such spell.
fn spell_record(view: &dyn pyreal_client_contract::GameView, id: u32) -> Value {
    view.spell(id).map_or(Value::Nil, |s| {
        Value::map()
            .with("id", id)
            .with("name", s.name.as_str())
            .with("icon", s.icon.map(|d| d.0))
            .with("known", view.is_spell_known(id))
            .with("school", s.school)
            .with("level", s.level)
            .with("category", view.spell_category(id))
            .with("description", view.spell_description(id))
            .with("difficulty", view.spell_cost(id).map(|c| c.0))
            .with("mana", view.spell_cost(id).map(|c| c.1))
            .with("range", view.spell_range(id).map(f64::from))
            .with("duration", view.spell_duration(id))
            .with(
                "beneficial",
                s.bitfield & pyreal_client_model::magic::spell_index::BENEFICIAL != 0,
            )
    })
}

fn recall_of(v: &Value) -> Result<pyreal_navigation::Recall, CallError> {
    use pyreal_navigation::Recall;
    match (v.as_str(), v.as_i64()) {
        (Some("lifestone"), _) => Ok(Recall::Lifestone),
        (Some("marketplace"), _) => Ok(Recall::Marketplace),
        (_, Some(n)) => u32::try_from(n)
            .map(Recall::Spell)
            .map_err(|_| bad("a recall spell is a spell id")),
        _ => Err(bad(
            "a recall is \"lifestone\", \"marketplace\" or a recall spell's id",
        )),
    }
}

/// The journey in progress as plugins read it.
fn trip_value(t: &pyreal_client_runtime::travel::TripView) -> Value {
    let place = crate::places::to_value;
    let mut v = Value::map()
        .with(
            "legs",
            Value::List(t.legs.iter().map(crate::nav::leg_value).collect()),
        )
        .with("leg", i64::try_from(t.leg).unwrap_or(0) + 1)
        .with("goal", place(&t.goal))
        .with("route", Value::List(t.route.iter().map(place).collect()))
        .with("way", Value::List(t.way.iter().map(place).collect()));
    if let Some(target) = &t.target {
        v = v.with("target", place(target));
    }
    v
}

/// One entry of a list of places a plugin reads: what it is and where, for the list's filter, and
/// where its value comes from. The value is made only for an entry the filter keeps: a world's
/// lists run to thousands (the portals and places of its era), and a search keeps a few hundred.
struct Listed<'a> {
    kind: &'static str,
    name: &'a str,
    at: Option<Position>,
    of: Entry<'a>,
}

/// What a listed entry is made from.
enum Entry<'a> {
    Portal(&'a pyreal_navigation::PortalEdge),
    MapPlace(&'a pyreal_client_contract::panels::map::MapPlace, Position),
    Place(&'a pyreal_navigation::KnownPlace),
    /// A town or landmark the map marks that the world's record keeps too: the map's name and
    /// kind, standing where the record stands it.
    Town(
        &'a pyreal_client_contract::panels::map::MapPlace,
        &'a pyreal_navigation::KnownPlace,
    ),
}

#[cfg(test)]
thread_local! {
    /// How many listed entries' values were made, for a test of how much a list costs.
    pub(crate) static VALUES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Entry<'_> {
    /// The value a plugin gets.
    fn value(&self) -> Value {
        #[cfg(test)]
        VALUES_MADE.with(|n| n.set(n.get() + 1));
        match self {
            Self::Portal(e) => portal_value(e),
            Self::MapPlace(p, at) => Value::map()
                .with("kind", p.kind.word())
                .with("name", p.name.as_str())
                .with("source", "data")
                .with("at", crate::places::to_value(at)),
            Self::Place(p) => place_value(p),
            Self::Town(m, p) => {
                let v = Value::map()
                    .with("kind", m.kind.word())
                    .with("name", m.name.as_str())
                    .with("source", "data")
                    .with("at", crate::places::to_value(&p.at))
                    .with("seen", i64::try_from(p.last_seen).unwrap_or(i64::MAX));
                match p.wcid {
                    Some(w) => v.with("class", w),
                    None => v,
                }
            }
        }
    }
}

/// Whether `name` holds `want`, already lower case, without regard to case.
fn holds(name: &str, want: &str) -> bool {
    if want.is_empty() {
        return true;
    }
    if name.is_ascii() && want.is_ascii() {
        let (h, n) = (name.as_bytes(), want.as_bytes());
        return h.len() >= n.len()
            && h.windows(n.len())
                .any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b));
    }
    name.to_lowercase().contains(want)
}

/// How many places a search answers unless it asks for another number.
const SEARCH_LIMIT: usize = 8;

/// What a plugin asked a list of places to keep (`nav.known_places{ ... }`,
/// `nav.known_portals{ ... }`): those whose name holds `name` (without case), of `kind` (one word
/// or a list), standing in `landblock` (a portal leading into it too), within `within` meters of
/// `near` (a place; the character when left out), nearest first when measured from somewhere, at
/// most `limit` of them (no more than [`LIST_MOST`]) from the `from`th. An ask that narrows
/// nothing answers a page of [`LIST_PAGE`] unless its `limit` says, nearest the character first,
/// or in name order where there is nowhere to measure from.
#[derive(Default)]
struct ListFilter {
    name: Option<String>,
    kinds: Option<Vec<String>>,
    near: Option<Position>,
    within: Option<f32>,
    limit: Option<usize>,
    landblock: Option<u16>,
    /// The entries passed over before the page: its `from`, less one.
    from: usize,
}

/// Whether `p` stands in landblock `lb`.
fn in_landblock(p: &Position, lb: u16) -> bool {
    p.cell.0 >> 16 == u32::from(lb)
}

/// An entry a list keeps: how far it is from where the list is measured (0 where it is not), its
/// place in the list as built, and the entry.
type Kept<'a> = (f32, usize, Listed<'a>);

/// The order of a list's entries: the nearest first, then by name without regard to case, then by
/// where each stands, then as the list was built. A whole order, so a page of it neither overlaps
/// nor skips the next page of the same state.
fn list_order(a: &Kept<'_>, b: &Kept<'_>) -> std::cmp::Ordering {
    let at = |l: &Listed<'_>| {
        l.at.map(|p| {
            let o = p.frame.origin;
            (p.cell.0, o.x, o.y, o.z)
        })
    };
    let place = |x: &Listed<'_>, y: &Listed<'_>| match (at(x), at(y)) {
        (Some(p), Some(q)) => {
            p.0.cmp(&q.0)
                .then(p.1.total_cmp(&q.1))
                .then(p.2.total_cmp(&q.2))
                .then(p.3.total_cmp(&q.3))
        }
        (p, q) => p.is_none().cmp(&q.is_none()),
    };
    a.0.total_cmp(&b.0)
        .then_with(|| lower(a.2.name).cmp(lower(b.2.name)))
        .then_with(|| a.2.name.cmp(b.2.name))
        .then_with(|| place(&a.2, &b.2))
        .then(a.1.cmp(&b.1))
}

/// A name's characters without regard to case.
fn lower(name: &str) -> impl Iterator<Item = char> + '_ {
    name.chars().flat_map(char::to_lowercase)
}

/// Put `list[from..end]` in [`list_order`], each entry there the one that order puts there,
/// without ordering the rest: the entries before the page and after it are only set apart.
fn order_page(list: &mut [Kept<'_>], from: usize, end: usize) {
    if from > 0 {
        list.select_nth_unstable_by(from, list_order);
    }
    let page = &mut list[from..];
    let n = end - from;
    if n < page.len() {
        page.select_nth_unstable_by(n - 1, list_order);
    }
    page[..n].sort_unstable_by(list_order);
}

impl ListFilter {
    /// Whether the ask narrows the list (by a name, a kind, a landblock or a distance), rather
    /// than asking a page of all of it.
    fn narrows(&self) -> bool {
        self.name.is_some()
            || self.kinds.is_some()
            || self.landblock.is_some()
            || self.within.is_some()
    }

    /// The most entries the ask answers: its `limit`, no more than [`LIST_MOST`]; unless given,
    /// [`LIST_PAGE`] for an ask that narrows nothing, and every one kept for one that narrows.
    fn most(&self) -> Option<usize> {
        match self.limit {
            Some(n) => Some(n.min(LIST_MOST)),
            None => (!self.narrows()).then_some(LIST_PAGE),
        }
    }

    fn apply(&self, list: Vec<Listed<'_>>) -> Value {
        let mut kept: Vec<Kept<'_>> = list
            .into_iter()
            .enumerate()
            .filter(|(_, l)| {
                self.name.as_ref().is_none_or(|n| holds(l.name, n))
                    && self
                        .kinds
                        .as_ref()
                        .is_none_or(|k| k.iter().any(|k| k == l.kind))
                    && self.landblock.is_none_or(|lb| {
                        l.at.is_some_and(|at| in_landblock(&at, lb))
                            || matches!(l.of, Entry::Portal(e)
                                if e.to.is_some_and(|to| in_landblock(&to, lb)))
                    })
            })
            .filter_map(|(i, l)| {
                let d = match (&self.near, &l.at) {
                    (Some(near), Some(at)) => pyreal_navigation::global_distance(near, at),
                    (Some(_), None) => return self.within.is_none().then_some((f32::MAX, i, l)),
                    (None, _) => 0.0,
                };
                self.within.is_none_or(|w| d <= w).then_some((d, i, l))
            })
            .collect();
        let end = self
            .most()
            .map_or(kept.len(), |n| self.from.saturating_add(n))
            .min(kept.len());
        if self.from >= end {
            return Value::List(Vec::new());
        }
        // Measured, the nearest first; a page of everything from nowhere, in name order; else as
        // the stores keep them. Only the page is put in order, and only its values are made.
        if self.near.is_some() || !self.narrows() {
            order_page(&mut kept, self.from, end);
        }
        Value::List(
            kept.drain(self.from..end)
                .map(|(_, _, l)| l.of.value())
                .collect(),
        )
    }
}

/// The portals this world's store knows, as plugins list them.
fn portals_value(store: &pyreal_navigation::PortalStore) -> Vec<Listed<'_>> {
    store
        .portals()
        .iter()
        .map(|e| Listed {
            kind: "portal",
            name: &e.name,
            at: Some(e.from),
            of: Entry::Portal(e),
        })
        .collect()
}

/// A portal of the store as plugins read it.
fn portal_value(e: &pyreal_navigation::PortalEdge) -> Value {
    let mut v = Value::map()
        .with("name", e.name.as_str())
        .with("source", e.source.word())
        .with("from", crate::places::to_value(&e.from))
        .with("uses", e.uses)
        .with("failures", e.failures);
    if let Some(w) = e.wcid {
        v = v.with("class", w);
    }
    if let Some(t) = &e.to {
        v = v.with("to", crate::places::to_value(t));
    }
    if let Some(l) = e.levels.0 {
        v = v.with("min_level", l);
    }
    if let Some(l) = e.levels.1 {
        v = v.with("max_level", l);
    }
    if let Some(r) = &e.retired {
        v = v.with("retired", r.as_str());
    }
    if e.verified != 0 {
        v = v.with("verified", i64::try_from(e.verified).unwrap_or(i64::MAX));
    }
    v
}

/// The places the game's data names, as plugins list them: each `{ kind, name, source = "data",
/// at }`, on the ground where the map marks it; a town or landmark the world's record keeps too
/// (paired in `same`, the map's index first) where the record stands it, with its class and when
/// it was seen.
fn map_places_value<'a>(
    places: &'a [pyreal_client_contract::panels::map::MapPlace],
    store: Option<&'a pyreal_navigation::PlaceStore>,
    same: &[(usize, usize)],
) -> Vec<Listed<'a>> {
    places
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let kept = same
                .binary_search_by_key(&i, |&(m, _)| m)
                .ok()
                .and_then(|k| store?.places().get(same[k].1));
            if let Some(kept) = kept {
                return Some(Listed {
                    kind: p.kind.word(),
                    name: &p.name,
                    at: Some(kept.at),
                    of: Entry::Town(p, kept),
                });
            }
            let at = crate::places::from_map(p.ns, p.ew, 0.0)?;
            Some(Listed {
                kind: p.kind.word(),
                name: &p.name,
                at: Some(at),
                of: Entry::MapPlace(p, at),
            })
        })
        .collect()
}

/// This world's learned places, as plugins list them, less those `same` pairs with the map's
/// towns (listed with the map's).
fn places_value<'a>(
    store: &'a pyreal_navigation::PlaceStore,
    same: &[(usize, usize)],
) -> Vec<Listed<'a>> {
    let mut taken: Vec<usize> = same.iter().map(|&(_, s)| s).collect();
    taken.sort_unstable();
    store
        .places()
        .iter()
        .enumerate()
        // A lever is no place to go: it is what opens a door on the way.
        .filter(|(_, p)| !crate::places::lever(p.kind))
        .filter(|(i, _)| taken.binary_search(i).is_err())
        .map(|(_, p)| Listed {
            kind: p.kind.word(),
            name: &p.name,
            at: Some(p.at),
            of: Entry::Place(p),
        })
        .collect()
}

/// A learned place as plugins read it.
fn place_value(p: &pyreal_navigation::KnownPlace) -> Value {
    let mut v = Value::map()
        .with("kind", p.kind.word())
        .with("name", p.name.as_str())
        .with("source", p.source.word())
        .with("at", crate::places::to_value(&p.at))
        .with("seen", i64::try_from(p.last_seen).unwrap_or(i64::MAX));
    if let Some(w) = p.wcid {
        v = v.with("class", w);
    }
    if let Some(o) = &p.owner {
        v = v.with("owner", o.as_str());
    }
    if let Some(t) = &p.to {
        v = v.with("to", crate::places::to_value(t));
    }
    v
}

/// The character's learned recalls, as plugins read them.
fn recalls_value(store: &pyreal_navigation::PortalStore, character: &str) -> Value {
    Value::List(
        store
            .recalls()
            .iter()
            .filter(|r| r.character == character)
            .map(|r| {
                Value::map()
                    .with("recall", r.recall.word())
                    .with("to", crate::places::to_value(&r.to))
                    .with("uses", r.uses)
                    .with("verified", i64::try_from(r.verified).unwrap_or(i64::MAX))
            })
            .collect(),
    )
}

/// Acting through feature `f` needs every domain it acts in declared among the manifest's
/// permissions.
fn feature_permitted(slot: &SlotState, f: BotFeature) -> Result<(), CallError> {
    let missing: Vec<String> = f
        .domains()
        .iter()
        .filter(|d| {
            !slot
                .manifest
                .permissions
                .contains_key(&Permission::Auto(**d))
        })
        .map(|d| format!("auto.{}", d.name()))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(CallError::Failed(format!(
            "{} needs the {} permission",
            f.name(),
            missing.join(" and ")
        )))
    }
}

/// Whether an option's value switches it on.
fn is_on(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(v) => {
            v.as_f64().is_some_and(|x| x != 0.0)
                || v.as_str().is_some_and(|t| t.eq_ignore_ascii_case("true"))
        }
        None => false,
    }
}

/// An option's value as text: `true` or `false`, a number as written, or the text.
pub(crate) fn value_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::Bool(b)) => b.to_string(),
        Some(v) => v
            .as_str()
            .map(str::to_owned)
            .or_else(|| v.as_f64().map(|x| x.to_string()))
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The native feature a VTank option switches, by VTank's name.
#[must_use]
pub fn vtank_option(name: &str) -> Option<BotFeature> {
    const OPTIONS: [(&str, BotFeature); 4] = [
        ("enablebuffing", BotFeature::SelfBuff),
        ("enablecombat", BotFeature::Combat),
        ("enablelooting", BotFeature::Loot),
        ("enablenav", BotFeature::CombatRoute),
    ];
    let name = name.trim().to_ascii_lowercase();
    OPTIONS.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}

/// A native feature's published state, as a plugin reads it.
fn feature_value(f: &pyreal_automation::FeatureStatus) -> Value {
    use pyreal_automation::GateKind;
    let gate = match f.gate {
        GateKind::Allowed => "allowed",
        GateKind::AtTheKeyboard => "at_the_keyboard",
        GateKind::NotAllowed => "not_allowed",
    };
    let mut v = Value::map()
        .with("key", f.feature.key())
        .with("name", f.feature.name())
        .with("on", f.on)
        .with("gate", gate)
        .with("away", f.away)
        .with("state", f.state.name())
        .with(
            "notes",
            Value::List(
                f.report
                    .notes
                    .iter()
                    .map(|n| Value::from(n.as_str()))
                    .collect(),
            ),
        );
    if let Some(t) = &f.sentence {
        v = v.with("sentence", t.as_str());
    }
    if let Some(r) = f.state.reason() {
        v = v.with("reason", r);
    }
    if let Some(t) = &f.report.settings {
        v = v.with("settings", t.as_str());
    }
    if let Some(t) = &f.report.doing {
        v = v.with("doing", t.as_str());
    }
    if let Some(l) = &f.lease {
        let mut h = Value::map()
            .with("plugin", l.plugin.as_str())
            .with("name", l.name.as_str())
            .with("runs", l.runs);
        if let Some(d) = &l.doing {
            h = h.with("doing", d.as_str());
        }
        v = v.with("holder", h);
    }
    v
}

#[cfg(test)]
mod journey_allow_tests {
    use super::*;

    #[test]
    fn a_plugins_journey_takes_a_fall_that_hurts_only_up_to_the_share_of_health_it_gives() {
        let share = |v: Value| {
            journey_allow(&Value::map().with("max_fall_health_share", v), true).map(|a| a.0)
        };
        assert_eq!(
            journey_allow(&Value::Nil, true)
                .expect("reads")
                .0
                .fall_share,
            0.0
        );
        assert_eq!(share(Value::from(0.25)).expect("reads").fall_share, 0.25);
        assert_eq!(share(Value::from(0)).expect("reads").fall_share, 0.0);
        assert_eq!(share(Value::from(1)).expect("reads").fall_share, 1.0);
        for refused in [
            Value::from(1.01),
            Value::from(-0.1),
            Value::from(f64::NAN),
            Value::from("a quarter"),
            Value::from(true),
        ] {
            assert!(share(refused.clone()).is_err(), "{refused:?}");
        }
        // The rest as before: a recall cast only where buffs may be cast.
        let on_foot = journey_allow(
            &Value::map().with("portals", false).with("recalls", false),
            true,
        )
        .expect("reads");
        assert!(!on_foot.0.portals && !on_foot.0.items && !on_foot.0.spells);
        assert!(!journey_allow(&Value::Nil, false).expect("reads").0.spells);
    }
}

#[cfg(test)]
pub(crate) mod list_tests {
    //! Behaviour: none (what a list of a world's places costs a plugin that asks for it, and how
    //! it is paged).
    use super::*;
    use pyreal_navigation::{
        EdgeSource, KnownPlace, PlaceKind, PlaceStore, PortalEdge, PortalStore,
    };
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    /// An outdoor place in landblock `(x, y)`.
    pub(crate) fn at(x: u32, y: u32) -> Position {
        Position::new(
            CellId((((x << 8) | y) << 16) | 1),
            Frame::new(Vec3::new(12.0, 12.0, 0.0), Quat::IDENTITY),
        )
    }

    /// How many listed entries' values this thread has made.
    pub(crate) fn made() -> usize {
        VALUES_MADE.with(std::cell::Cell::get)
    }

    /// A world's stores, generated: `portals` portals (one in 47 a Drudge Hideout) standing a
    /// landblock apart across the map, and `places` people and shops standing north of them,
    /// two people to a landblock.
    pub(crate) fn world_stores(portals: u32, places: u32) -> (PortalStore, PlaceStore) {
        let mut p = PortalStore::new("W");
        p.merge((0..portals).map(|i| PortalEdge {
            source: EdgeSource::Hint,
            wcid: Some(i),
            name: if i % 47 == 0 {
                format!("Drudge Hideout {i}")
            } else {
                format!("Portal to Place {i}")
            },
            from: at(i % 250, i / 250),
            to: Some(at((i + 7) % 250, i / 250)),
            verified: 0,
            uses: 0,
            failures: 0,
            levels: (None, None),
            retired: None,
            requires: Vec::new(),
            traits: Vec::new(),
        }));
        let mut s = PlaceStore::new("W");
        s.merge((0..places).map(|i| KnownPlace {
            kind: if i % 2 == 0 {
                PlaceKind::Npc
            } else {
                PlaceKind::Vendor
            },
            source: EdgeSource::Hint,
            wcid: Some(100_000 + i),
            name: format!("Person {i}"),
            at: at((i / 2) % 250, (i / 2) / 250 + 30),
            first_seen: 0,
            last_seen: 0,
            owner: None,
            to: None,
        }));
        (p, s)
    }

    /// The portals and places of `stores` as one list.
    fn listed<'a>((p, s): &'a (PortalStore, PlaceStore)) -> Vec<Listed<'a>> {
        let mut list = portals_value(p);
        list.extend(places_value(s, &[]));
        list
    }

    /// What a list asked of `stores` answers, with how many values it made.
    fn answer(filter: &ListFilter, stores: &(PortalStore, PlaceStore)) -> (Vec<Value>, usize) {
        let before = made();
        let v = filter.apply(listed(stores));
        let list = v.as_list().expect("a list").to_vec();
        (list, made() - before)
    }

    /// A list's entry by name and where it stands, as a plugin can tell them apart.
    fn key(v: &Value) -> (String, Option<i64>) {
        let at = match v.get("at") {
            a if a.is_nil() => v.get("from"),
            a => a,
        };
        (
            v.get("name").as_str().unwrap_or_default().to_owned(),
            at.get("cell").as_i64(),
        )
    }

    /// How far an entry stands from `near`.
    fn far(v: &Value, near: &Position) -> f32 {
        let at = match v.get("at") {
            a if a.is_nil() => v.get("from"),
            a => a,
        };
        pyreal_navigation::global_distance(near, &crate::places::from_value(at).expect("a place"))
    }

    /// A page of a world-sized list that narrows nothing: the nearest hundred, each value made
    /// only for those answered; the next from where it ended, until a page shorter than its
    /// limit; each entry on one page only, and every one on some page.
    #[test]
    fn a_list_that_narrows_nothing_answers_a_page_nearest_first_and_the_rest_page_by_page() {
        let stores = world_stores(4700, 12_600);
        let near = at(3, 31);
        let page = |from: usize, limit: Option<usize>| ListFilter {
            near: Some(near),
            from,
            limit,
            ..ListFilter::default()
        };
        let (first, values) = answer(&page(0, None), &stores);
        assert_eq!(first.len(), LIST_PAGE);
        assert_eq!(values, LIST_PAGE, "not the 17,300 there are");
        assert!(
            first
                .windows(2)
                .all(|w| far(&w[0], &near) <= far(&w[1], &near)),
            "the nearest first"
        );
        assert_eq!(
            far(&first[0], &near),
            0.0,
            "what stands where it is measured from"
        );
        // Every entry, page by page of the most a page may hold.
        let mut seen = std::collections::BTreeSet::new();
        let mut from = 0;
        let mut last = 0.0_f32;
        loop {
            let (got, values) = answer(&page(from, Some(LIST_MOST)), &stores);
            assert_eq!(values, got.len());
            if let Some(f) = got.first() {
                assert!(far(f, &near) >= last, "a page goes on from the last");
            }
            last = got.last().map_or(last, |l| far(l, &near));
            for v in &got {
                assert!(seen.insert(key(v)), "{v:?} on two pages");
            }
            from += got.len();
            if got.len() < LIST_MOST {
                break;
            }
        }
        assert_eq!(seen.len(), 4700 + 12_600, "every entry on some page");
        // A page past the end is empty, and makes nothing.
        let (past, values) = answer(&page(17_300, None), &stores);
        assert!(past.is_empty());
        assert_eq!(values, 0);
        // The second page is the next hundred of the same order.
        let (two, _) = answer(&page(0, Some(200)), &stores);
        let (second, _) = answer(&page(100, None), &stores);
        assert_eq!(second, two[100..].to_vec());
        assert_eq!(first, two[..100].to_vec());
    }

    /// A limit past the most a list answers answers that many, whether the ask narrows or not;
    /// one that narrows with no limit answers every match, as it always has.
    #[test]
    fn a_list_answers_at_most_its_cap_however_large_a_limit_it_asks() {
        let stores = world_stores(4700, 12_600);
        let (all, values) = answer(
            &ListFilter {
                near: Some(at(0, 0)),
                limit: Some(1000),
                ..ListFilter::default()
            },
            &stores,
        );
        assert_eq!(all.len(), LIST_MOST);
        assert_eq!(values, LIST_MOST);
        let people = |limit| ListFilter {
            kinds: Some(vec!["npc".to_owned()]),
            limit,
            ..ListFilter::default()
        };
        assert_eq!(answer(&people(Some(1000)), &stores).0.len(), LIST_MOST);
        assert_eq!(answer(&people(None), &stores).0.len(), 6300, "every match");
    }

    /// With nowhere to measure from (before the character is in the world), a list that narrows
    /// nothing is paged in name order, without regard to case; equal names by where each stands.
    #[test]
    fn a_list_with_nowhere_to_measure_from_is_paged_in_name_order() {
        let mut places = PlaceStore::new("W");
        places.merge(
            [
                ("beta", 2),
                ("Alpha", 9),
                ("alpha", 3),
                ("Gamma", 5),
                ("alpha", 1),
            ]
            .into_iter()
            .map(|(name, x)| KnownPlace {
                kind: PlaceKind::Npc,
                source: EdgeSource::Hint,
                wcid: None,
                name: name.to_owned(),
                at: at(x, 0),
                first_seen: 0,
                last_seen: 0,
                owner: None,
                to: None,
            }),
        );
        let names = |from, limit| {
            ListFilter {
                from,
                limit,
                ..ListFilter::default()
            }
            .apply(places_value(&places, &[]))
            .as_list()
            .expect("a list")
            .iter()
            .map(|v| (key(v).0, key(v).1.map(|c| c >> 24)))
            .collect::<Vec<_>>()
        };
        let n = |s: &str, x: i64| (s.to_owned(), Some(x));
        assert_eq!(
            names(0, None),
            [
                n("Alpha", 9),
                n("alpha", 1),
                n("alpha", 3),
                n("beta", 2),
                n("Gamma", 5)
            ]
        );
        assert_eq!(names(3, Some(1)), [n("beta", 2)]);
        assert_eq!(names(4, Some(5)), [n("Gamma", 5)], "the last page is short");
    }

    /// As many portals and places as the end of retail's package holds: a search over them makes
    /// the values of what it keeps, not of the whole world, so it fits a plugin's budget.
    #[test]
    fn a_search_over_a_whole_eras_places_makes_only_what_it_keeps() {
        let (portals, places) = world_stores(4700, 6600);
        assert_eq!(portals.portals().len(), 4700);
        assert_eq!(places.places().len(), 6600);
        let filter = |name: Option<&str>| ListFilter {
            name: name.map(str::to_owned),
            near: Some(at(0, 0)),
            limit: Some(200),
            ..ListFilter::default()
        };
        // A name searched for: what holds it, nearest first, up to the limit.
        let before = made();
        let found = filter(Some("hideout")).apply(portals_value(&portals));
        let found = found.as_list().expect("a list");
        assert_eq!(found.len(), 100, "every portal of that name");
        assert!(found.iter().all(|v| v
            .get("name")
            .as_str()
            .is_some_and(|n| n.contains("Hideout"))));
        assert_eq!(made() - before, 100, "values made only for those kept");
        // Nothing typed: the nearest of everything, up to the limit; the nearest first.
        let before = made();
        let mut list = portals_value(&portals);
        list.extend(places_value(&places, &[]));
        let nearest = filter(None).apply(list);
        let nearest = nearest.as_list().expect("a list");
        assert_eq!(nearest.len(), 200);
        assert_eq!(made() - before, 200, "not the 11,300 there are");
        assert_eq!(
            nearest[0].get("from").get("cell").as_i64(),
            Some(i64::from(at(0, 0).cell.0)),
            "the nearest first"
        );
        // One landblock's: the portals standing in it and those leading into it, and the places
        // standing in it, each value made only for those kept.
        let before = made();
        let mut list = portals_value(&portals);
        list.extend(places_value(&places, &[]));
        let here = ListFilter {
            landblock: Some(0x0A00),
            ..ListFilter::default()
        }
        .apply(list);
        let here = here.as_list().expect("a list");
        assert_eq!(
            made() - before,
            here.len(),
            "values made only for those kept"
        );
        let lb = |v: &Value, k: &str| {
            v.get(k)
                .get("cell")
                .as_i64()
                .map(|c| c >> 24 << 8 | (c >> 16 & 0xFF))
        };
        assert!(!here.is_empty());
        assert!(
            here.iter().all(|v| lb(v, "from") == Some(0x0A00)
                || lb(v, "to") == Some(0x0A00)
                || lb(v, "at") == Some(0x0A00)),
            "{here:?}"
        );
        assert!(
            here.iter()
                .any(|v| lb(v, "to") == Some(0x0A00) && lb(v, "from") != Some(0x0A00)),
            "a portal elsewhere that leads in"
        );
        // A name's case does not matter, nor where it falls in the name.
        assert!(holds("Portal to Drudge Hideout", "drudge hideout"));
        assert!(holds("ÆRLINTHE Portal", "ærlinthe"));
        assert!(!holds("Portal to Arwic", "hideout"));
    }
}
