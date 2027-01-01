//! The pre-game view: what the application knows before a character is in the world, and what the
//! pre-game screens hand back.
//!
//! The data-patch, character-management, creation, disconnected and (for its logout prompt and
//! barber tables) gameplay screens read a handful of facts that the client keeps in process
//! globals: whether the socket is connected, the character list, the world name, the last
//! verification code. A rebuild has to hand them over explicitly, and this is the value it hands
//! over. The host assembles one per frame from the session and delivers it to the current screen
//! at the start of the UI frame, before input and deliveries.
//!
//! The other direction is here too: the player-session operations the character screens ask for
//! (`CharacterAction`, `CharGenAction`) travel back as [`crate::UiRequest`]s.

use pyreal_primitives::ObjectId;

use crate::persist::CharacterSet;

/// What character select tells the player when [`PregameView::newer_pyreal_needed`].
pub const NEWER_PYREAL_NEEDED: &str = "This server requires a newer version of Pyreal. The server \
    list displays a Download button when a newer release is available.";

/// What the application knows and the pre-game screens read out of globals.
///
/// The *values* come from the client session; the *meanings* are the screens'.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PregameView {
    /// Whether the network layer reports a live connection, read by the data-patch screen each frame.
    pub connected: bool,
    /// Whether a packet controller exists at all. With `--connect` it does; without it there is no
    /// network in this build, and the screen's own documented condition
    /// (`!has_packet_controller || received_set`) is what carries the flow forward.
    pub has_packet_controller: bool,
    /// The UI persistent data's received-set flag — false until the first `0xF658` arrives.
    pub received_set: bool,
    /// The character list itself, applied through the persistent-data object's
    /// character-set notice once per notice.
    pub character_set: Option<CharacterSet>,
    /// How many `0xF658` **notices** the application has raised.
    ///
    /// The character set is a notice, and a notice arrives once — but [`PregameView`] is a
    /// per-frame snapshot, and comparing the *set* with last frame's would miss a repeat. ACE
    /// re-sends an identical list on log-off (`0xF653` and `0xF658` in the same instant, all five
    /// recorded sessions), and an identical value is not an edge: the second notice would be
    /// silently dropped. A count changes even when the payload does not.
    pub character_set_notices: u32,
    /// The world name from `0xF7E1 Login_WorldInfo`.
    ///
    /// The character-management screen reads it from the client interface and pushes it into
    /// element `0x1000039B`, so like the character set it
    /// is a process global that a rebuild has to hand over.
    pub world_name: Option<String>,
    /// The character screen's message from `0xF65A Login_CharacterScreenMessage`, when the
    /// server sent one: what a world says to the players choosing a character.
    pub character_screen_message: Option<String>,
    /// What the plugin that logged the character out says about it, until a world is entered, the
    /// connection ends or the player closes it ([`crate::UiRequest::DismissPluginNotice`]).
    pub plugin_notice: Option<PluginNotice>,
    /// Whether the session reached the CharSel → InGame edge.
    pub in_world: bool,
    /// The character the player last selected on the character list, carried from character
    /// select to whatever comes after it, and back. `None` until a front end names one.
    pub selected_avatar: Option<ObjectId>,
    /// The name of the character this session entered the world as.
    ///
    /// The automatic-layout path reads the player's singular object name, and it is
    /// half of the automatic layout file's name. This build has no world-object singleton to ask,
    /// so the application records the name it entered with — the same value, one step earlier.
    pub entered_character: Option<String>,
    /// The server-died or character-error notice supplies the
    /// error string carried into the queued error UI mode (string table `0x10000002`).
    pub error: Option<String>,
    /// Why the session ended, when it has: the notice [`Self::error`] is the text of.
    pub disconnect: Option<DisconnectNotice>,
    /// The server's last line about the session's end, when one came shortly before it
    /// ([`crate::disconnect::about_session_end`]).
    pub disconnect_line: Option<String>,
    /// How many times the server logged the character off unasked (`0xF653` with no request
    /// behind it), and its last line about that when one came.
    pub server_log_offs: u32,
    pub server_log_off_line: Option<String>,
    /// Where the game is, from connecting to the world and out again. The runtime's, so every UI
    /// follows the same flow; see [`GamePhase`].
    pub phase: GamePhase,
    /// How many times [`Self::phase`] has changed. A phase is a level a UI can read any frame;
    /// this is the edge, for a UI that acts once per change.
    pub phase_changes: u32,
    /// `0xF643 Character_CharGenVerificationResponse`'s code, applied once on the edge.
    ///
    /// The verification handler forwards this code to character management and the creation
    /// wizard through their notice handlers.
    pub chargen_response: Option<u32>,
    /// How many `0xF643`s have arrived — **a notice is a count, not a value**.
    ///
    /// The same holds as for `0xF658`: two refusals in a row carry the same code, and a
    /// value comparison cannot see the second. The char-gen verification notice
    /// is raised on **every** arm of the verification-response handler, so a player
    /// who presses RESTORE, is told the name is taken, and presses it again must get their second
    /// please-wait modal taken down too.
    pub chargen_response_notices: u32,
    /// `0xF658`'s Throne of Destiny flag, which
    /// gates the Viamontian heritage and the Sanamar start area.
    pub account_has_tod: bool,
    /// The rules the world plays by (`--world-profile`), for the screens before the world: which
    /// heritages character creation's Random picks among, what its fourth starting town is called.
    pub world_rules: pyreal_primitives::WorldRules,
    /// The systems the world has, for the screens before the world: whether character creation
    /// warns of skill credits lost.
    pub era_features: pyreal_primitives::EraFeatures,
    /// The era the world plays, for the presets character creation offers.
    pub era: pyreal_primitives::EraId,
    /// The world's places for the map, as its server publishes them (`/places`); `None` until
    /// they come, and on a world that publishes none.
    pub map_places: Option<std::sync::Arc<str>>,
    /// The listed characters' looks as the world describes them before the world
    /// (`Py_CharacterLooks`); empty from a world that sends none.
    pub served_looks: Vec<ServedLook>,
    /// What the world says of the listed characters before the world (DreamWeave); empty from a
    /// world that says nothing.
    pub served_details: Vec<ServedDetails>,
    /// The world's `Py_Version` needs a newer Pyreal than this one, so no extension is used.
    pub newer_pyreal_needed: bool,
    /// `DDD_PatchtimeEnd`: there is nothing to patch.
    pub patch_finished: bool,
    /// The client is still making the world's art packs ready (the base pack opening, the
    /// world's own pack fetched, checked or opened): character select waits for it.
    pub loading: bool,
    /// Data-patch notifications, in arrival order, since the last frame.
    ///
    /// The client's route is a plugin registered by the data-patch screen; the cache walks the
    /// plugin array on every
    /// event. Here the events come off the session's queue-5 dispatcher, are queued for one frame,
    /// and are delivered to whichever screen is up — which is the same "only while it is up"
    /// lifetime the plugin registration gives, because a screen that is not the data-patch screen
    /// ignores them.
    pub ddd: Vec<DddEvent>,
    /// The independent client and C-runtime random seeds from which the opening character is
    /// drawn, decided once when the host brings the UI up.
    ///
    /// The client generator is seeded from the wall clock unconditionally. The C runtime's seed
    /// is set from the clock only if the sound device initialised, so a silent client keeps the
    /// runtime's default of 1. `None` until the shell has come up, in which case the wizard keeps
    /// its own `(1, 1)` — which is what a headless run ends up with anyway, and is why a headless
    /// roll is reproducible.
    pub chargen_seeds: Option<(i32, u32)>,
}

/// A listed character's look as its world describes it at character select.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServedLook {
    /// The character, as in the character list.
    pub id: ObjectId,
    pub setup: pyreal_primitives::DataId,
    /// 0 when the world named none.
    pub motion_table: pyreal_primitives::DataId,
    pub heritage: u32,
    pub level: u32,
    /// The scale's bits, so the view stays comparable.
    pub scale_bits: u32,
    pub palette: pyreal_primitives::DataId,
    /// Each palette set with its offset and length, as sent.
    pub subpalettes: Vec<(pyreal_primitives::DataId, u32, u32)>,
    /// Each part with its old and new texture.
    pub texture_changes: Vec<(u32, pyreal_primitives::DataId, pyreal_primitives::DataId)>,
    /// Each part with the model put in it.
    pub part_changes: Vec<(u32, pyreal_primitives::DataId)>,
}

/// What a world says of a listed character at character select, beside its look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServedDetails {
    /// The character, as in the character list.
    pub id: ObjectId,
    pub heritage: u32,
    pub level: u32,
    /// The town it is in or near.
    pub town: Option<String>,
    pub indoors: bool,
    /// When it was last played, in seconds since 1970; none when it never was.
    pub last_played: Option<u64>,
    /// Its banked offline experience bonus, in seconds.
    pub bonus_seconds: u32,
    /// The character has its offline bonus switched off; what it banked is kept.
    pub bonus_off: bool,
    /// What the bonus adds, in percent; 0 when the world did not say.
    pub bonus_percent: u32,
}

impl PregameView {
    /// The game goes on to `phase`: counted, and a plugin's notice let go of once a character is in
    /// the world or the session has ended, the character screen it was for being over.
    pub fn enter_phase(&mut self, phase: GamePhase) {
        if matches!(phase, GamePhase::InWorld | GamePhase::Disconnected(_)) {
            self.plugin_notice = None;
        }
        self.phase = phase;
        self.phase_changes = self.phase_changes.wrapping_add(1);
    }
}

/// A plugin's notice on the character screen, each part one plain line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginNotice {
    /// The plugin's name, as the plugin host gives it.
    pub plugin: String,
    /// What it says.
    pub text: String,
}

/// Where the game is, as every UI follows it.
///
/// The runtime derives it each frame from the session and the requests the UI has made; a UI shows
/// the phase and asks for the next one, and does not decide it. Character creation is the one phase
/// a UI enters by asking (`UiRequest::CharacterCreation`): the session cannot tell the wizard from
/// the character list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum GamePhase {
    /// Connecting to the server, before the character list can be shown. Also the phase of a client
    /// with no server at all until its first frame.
    #[default]
    Connecting,
    /// The server is checking or patching the data files.
    Patching,
    /// The character list is up.
    CharacterSelect,
    /// The player is making a character.
    CharacterCreation,
    /// A character has been asked to log on, and is not in the world yet.
    EnteringWorld,
    /// A character is in the world.
    InWorld,
    /// The character has asked to leave the world and the server has not answered yet.
    LoggingOff,
    /// The session has ended, for this reason.
    Disconnected(DisconnectNotice),
}

/// Why a session ended, as the disconnected screen shows it. The text each one shows is
/// `pyreal_client_contract::disconnect`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectNotice {
    /// `0xF659 Character_CharacterError`, carrying the character-error value.
    CharacterError(u32),
    /// The server stopped answering, or a world entry timed out.
    ServerDied,
    /// `0xF7DC Login_AccountBooted`, with its reason if it carried one.
    Booted(Option<String>),
    /// `0xF7C1 Login_AccountBanned`: seconds from now until the ban ends (0 or less is permanent),
    /// and its reason.
    Banned { expiry: i32, reason: String },
    /// The transport's own error, by its string id.
    Net(String),
    /// The client refused the world's data, before the world was entered: what it says why.
    OverlayRefused(String),
}

/// A DDD event → the string id the data-patch screen shows for it, from table enum `0x10000002`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DddEvent {
    /// `DDD_PatchtimeInterrogation` → `ID_DataPatch_Interrogation`.
    PatchtimeInterrogation,
    /// `DDD_PatchtimePending` → `ID_DataPatch_Waiting` + variable `token_total`.
    PatchtimePending { total: u64 },
    /// `DDD_PatchtimeBegin` → `ID_DataPatch_Patching`; stores the expected byte count.
    PatchtimeBegin { expected: u64 },
    /// `DDD_DataDownloaded` → accumulate, then `ID_DataPatch_PatchProgress`.
    DataDownloaded { bytes: u64 },
    /// `DDD_PatchtimeEnd` → unregister the plugin, force the patch level to 1.0,
    /// `ID_DataPatch_PatchingDone`.
    PatchtimeEnd,
}

/// The mark a server puts before every listed name of a privileged account's characters (an
/// administrator's, say). The character's own name, the one it was made with, has none.
pub const PRIVILEGED_MARK: char = '+';

/// Whether `wanted`, a character's name as the player or a run's switches give it, names the
/// character the character list shows as `listed`: the same name ignoring ASCII case, with or
/// without the [`PRIVILEGED_MARK`] before it. Nothing else is loosened: `Playtester` names neither
/// `Playtester2` nor `+Playtester2`, and an empty name names nothing.
#[must_use]
pub fn names_character(listed: &str, wanted: &str) -> bool {
    !wanted.is_empty()
        && (listed.eq_ignore_ascii_case(wanted)
            || listed
                .strip_prefix(PRIVILEGED_MARK)
                .is_some_and(|own| own.eq_ignore_ascii_case(wanted)))
}

/// A player-session operation the character-management screen asks for. The screen has no
/// session; the host does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterAction {
    /// Log a character on — the two-step `0xF7C8` / `0xF657` exchange.
    LogOn(ObjectId),
    /// Delete a character — `0xF655`, addressed by **slot**.
    Delete(ObjectId),
    /// Restore a character — `0xF7D9`, on net queue 2.
    Restore(ObjectId),
}

/// What the character-generation wizard asks the host for.
#[derive(Debug, Clone, PartialEq)]
pub enum CharGenAction {
    /// The proto panel's send char gen result — `0xF656`.
    SendCharGenResult(Box<CharGenResultData>),
    /// Log on the character, the update's awaiting-character-set-for-login branch: the new
    /// character goes straight into the world.
    LogOn(ObjectId),
}

/// The values the char-gen result writes, in that struct's own vocabulary.
///
/// The UI crates may not depend on `pyreal-protocol` (the wire is the session's), so this is
/// the hand-off type: the host copies it field for field into
/// `pyreal_protocol::login::CharGenResult`, exactly as `character_set_from_login` copies the other
/// direction. Every field name is the client's.
#[derive(Debug, Clone, PartialEq)]
pub struct CharGenResultData {
    pub heritage_group: u32,
    pub gender: u32,
    pub eyes_strip: i32,
    pub nose_strip: i32,
    pub mouth_strip: i32,
    pub hair_color: i32,
    pub eye_color: i32,
    pub hair_style: i32,
    pub headgear_style: i32,
    pub headgear_color: u32,
    pub shirt_style: i32,
    pub shirt_color: u32,
    pub trousers_style: i32,
    pub trousers_color: u32,
    pub footwear_style: i32,
    pub footwear_color: u32,
    pub skin_shade: f64,
    pub hair_shade: f64,
    pub headgear_shade: f64,
    pub shirt_shade: f64,
    pub trousers_shade: f64,
    pub footwear_shade: f64,
    pub template_num: i32,
    pub strength: i32,
    pub endurance: i32,
    pub coordination: i32,
    pub quickness: i32,
    pub focus: i32,
    pub self_: i32,
    pub slot: i32,
    pub class_id: u32,
    /// `TOTAL_NUM_SKILLS` entries, indexed by skill id.
    pub skill_advancement_classes: Vec<i32>,
    pub name: String,
    pub start_area: u32,
    pub is_admin: i32,
    pub is_envoy: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A notice stays through the log-off it came with, the character screen, character creation and
    /// a refused entry; a character in the world, or the session's end, is the end of it.
    #[test]
    fn a_plugins_notice_lasts_until_a_world_is_entered_or_the_session_ends() {
        for end in [
            GamePhase::InWorld,
            GamePhase::Disconnected(DisconnectNotice::ServerDied),
        ] {
            let mut view = PregameView {
                plugin_notice: Some(PluginNotice {
                    plugin: "Tank".into(),
                    text: "Stopped: died 5 times.".into(),
                }),
                ..PregameView::default()
            };
            let changes = view.phase_changes;
            let kept = [
                GamePhase::LoggingOff,
                GamePhase::CharacterSelect,
                GamePhase::CharacterCreation,
                GamePhase::EnteringWorld,
                GamePhase::CharacterSelect,
            ];
            for phase in kept {
                view.enter_phase(phase.clone());
                assert!(view.plugin_notice.is_some(), "{phase:?}");
            }
            view.enter_phase(end.clone());
            assert_eq!(view.plugin_notice, None, "{end:?}");
            assert_eq!(view.phase, end);
            assert_eq!(view.phase_changes, changes + 6);
        }
    }

    /// A privileged account's character is listed with the mark and named without it; either
    /// spelling names it, in any case.
    #[test]
    fn a_name_names_its_character_with_or_without_the_privileged_mark() {
        assert!(names_character("+Playtester", "Playtester"));
        assert!(names_character("+Playtester", "playtester"));
        assert!(names_character("+Playtester", "+Playtester"));
        assert!(names_character("Playtester", "PLAYTESTER"));
    }

    /// Only the mark is set aside: a longer name, a mark in the wrong place, two marks and an empty
    /// name name nothing.
    #[test]
    fn a_name_does_not_name_a_character_whose_name_only_begins_with_it() {
        assert!(!names_character("Playtester2", "Playtester"));
        assert!(!names_character("+Playtester2", "Playtester"));
        assert!(!names_character("Playtester", "Playtester2"));
        assert!(!names_character("Play+tester", "Playtester"));
        assert!(!names_character("++Playtester", "Playtester"));
        assert!(!names_character("Playtester", "+Playtester"));
        assert!(!names_character("+", ""));
        assert!(!names_character("", ""));
    }
}
