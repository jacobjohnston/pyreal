//! Reconnecting after a lost connection, for the screens before the world: each frame the session
//! is read, an ending is handed to [`pyreal_launch::reconnect`], and what it answers is carried
//! out here (the lost session ended, the sign-in made again with the plan and password the
//! session began with, the character entered through the interface's automatic log-in).
//!
//! Automation comes back as at any login after a lost link, but waits for Start when it was not
//! running or the world limits bots ([`pyreal_launch::reconnect::holds_automation`]).

use pyreal_client_contract::pregame::{DisconnectNotice, GamePhase};
use pyreal_client_runtime::app::SessionStart;
use pyreal_horizon::front_door::{ReconnectAsk, ReconnectBox};
use pyreal_launch::reconnect::{
    holds_automation, At, Do, Ending, LinkWatch, Lost, Reconnect, Said, Stage, Target, FEATURE,
    QUIET_LIMIT,
};
use pyreal_launch::LaunchPlan;
use pyreal_plugin_api::{BotRule, DomainRule, WorldPolicy};
use pyreal_transport::conn::NetErrorCode;

use super::FrontDoor;

/// The log's line at a login automation waits at after a reconnect.
pub const AUTOMATION_HELD: &str =
    "Automation is paused because Pyreal signed in again after the connection was lost. Select Start to resume.";

/// A session's password, kept while reconnecting is on for its session and while it is tried
/// again.
#[derive(Default)]
struct Secret(String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// Begins a session on a start, or says why it could not.
type Begin = dyn FnMut(&mut crate::app::App, &SessionStart) -> Result<(), String>;

/// How a session is begun, for a test that carries the datagrams itself.
pub struct Connector(pub Box<Begin>);

impl std::fmt::Debug for Connector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connector")
    }
}

/// The interface's automatic log-in as the player had it.
#[derive(Debug, Clone)]
struct AutoLogin {
    on: bool,
    only_named: bool,
    immediate: bool,
    character: Option<String>,
}

/// The front door's reconnecting.
#[derive(Debug, Default)]
pub(super) struct Resume {
    machine: Reconnect,
    watch: LinkWatch,
    /// The plan and password the session was begun with, kept only while a reconnect could
    /// come ([`keeps`]).
    begun: Option<(LaunchPlan, Secret)>,
    /// The session as it last stood whole: where, as whom, on which world, and whether the
    /// macro ran.
    stage: Option<Stage>,
    character: Option<String>,
    dreamweave: bool,
    macro_ran: bool,
    /// The world lets the client reconnect, and limits bots.
    allowed: bool,
    bots_limited: bool,
    /// The session's ending has been taken up.
    noticed: bool,
    /// The link was called lost after the computer slept.
    slept: bool,
    /// The automatic log-in before a try changed it.
    kept_options: Option<AutoLogin>,
    /// A password typed for the session, still to be kept once the server takes the login.
    typed: Option<super::Typed>,
    last_wall: Option<std::time::SystemTime>,
    /// How far a test has moved the clock on, and its own limit on the server's silence.
    clock_ahead: f64,
    quiet_limit: Option<f64>,
    /// A test's world refuses reconnecting, where no plugin host holds its policy.
    refused_by_test: bool,
}

impl Resume {
    /// Whether a try is under way.
    pub(super) fn trying(&self) -> bool {
        self.machine.trying()
    }

    /// Whether the reconnect box is up, trying or given up.
    pub(super) fn active(&self) -> bool {
        self.machine.active()
    }
}

/// Whether the plan and password stay kept: through a try, else only for a session that stands
/// `whole` while the player has reconnecting `on` and the world has it `allowed`.
const fn keeps(trying: bool, whole: bool, on: bool, allowed: bool) -> bool {
    trying || (whole && on && allowed)
}

/// Where a session in `phase` stands; none once it has ended.
fn stage_of(phase: &GamePhase) -> Option<Stage> {
    Some(match phase {
        GamePhase::Connecting | GamePhase::Patching => Stage::SigningIn,
        // A log-off the player asked for is as good as done.
        GamePhase::CharacterSelect | GamePhase::CharacterCreation | GamePhase::LoggingOff => {
            Stage::CharacterSelect
        }
        GamePhase::EnteringWorld => Stage::Entering,
        GamePhase::InWorld => Stage::InWorld,
        GamePhase::Disconnected(_) => return None,
    })
}

/// A session's end notice as the rules know it.
fn ending_of(notice: &DisconnectNotice, slept: bool) -> Ending {
    match notice {
        DisconnectNotice::ServerDied if slept => Ending::LinkLostAsleep,
        DisconnectNotice::ServerDied => Ending::LinkLost,
        DisconnectNotice::CharacterError(code) => Ending::CharacterError(*code),
        DisconnectNotice::Booted(_) => Ending::Booted,
        DisconnectNotice::Banned { .. } => Ending::Banned,
        DisconnectNotice::Net(id) => NetErrorCode::ALL
            .into_iter()
            .find(|c| c.id_string() == id)
            .map_or(Ending::Other, sign_in_ending),
        DisconnectNotice::OverlayRefused(_) => Ending::Other,
    }
}

/// A sign-in that ended before the link was up: nothing answered, or the server refused.
fn sign_in_ending(code: NetErrorCode) -> Ending {
    use NetErrorCode as E;
    match code {
        E::ClientTimedOutServer
        | E::ServerTimedOutClient
        | E::ServerClosedConnection
        | E::NoLogonServer
        | E::AbortedHandshake
        | E::BadServerAddress
        | E::CantBind
        | E::CantSocket
        | E::Generic => Ending::Unanswered,
        _ => Ending::Refused,
    }
}

/// Whether the world limits bots at all: a rule short of `allow` for a feature or a domain, or a
/// longest session. One character at a time (`multi_client`) is no limit on a single one.
pub(super) fn bots_limited(p: &WorldPolicy) -> bool {
    p.bots.max_session_hours > 0
        || p.bots.default != BotRule::Allow
        || p.bots
            .rules
            .iter()
            .any(|(k, r)| k != "multi_client" && *r != BotRule::Allow)
        || p.default != DomainRule::Allow
        || p.automation.values().any(|r| *r != DomainRule::Allow)
}

impl FrontDoor {
    /// The time reconnecting goes by, in seconds.
    fn reconnect_now(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64() + self.resume.clock_ahead
    }

    /// Move reconnecting's clock on by `secs`, for a test that does not wait.
    pub fn reconnect_clock_ahead(&mut self, secs: f64) {
        self.resume.clock_ahead += secs;
    }

    /// Call a silent link lost after `secs`, for a test that does not wait the forty.
    pub fn reconnect_quiet_limit(&mut self, secs: f64) {
        self.resume.quiet_limit = Some(secs);
    }

    /// Have the world refuse reconnecting, for a test with no plugin host to hold its policy.
    pub fn reconnect_world_refuses(&mut self) {
        self.resume.refused_by_test = true;
    }

    /// Whether a password is kept to sign in again with, for a test.
    #[must_use]
    pub fn reconnect_keeps_password(&self) -> bool {
        self.resume.begun.is_some()
    }

    /// Begin sessions with `connector` in place of the network.
    pub fn set_connector(&mut self, connector: Connector) {
        self.connector = Some(connector);
    }

    /// Begin a session on `start`.
    pub(super) fn begin(
        &mut self,
        app: &mut crate::app::App,
        start: &SessionStart,
    ) -> Result<(), String> {
        match self.connector.as_mut() {
            Some(c) => (c.0)(app, start),
            None => app.begin_session(start).map_err(|e| e.to_string()),
        }
    }

    /// A session has begun from `plan` with `password`: both are kept to sign in again with,
    /// while the player has reconnecting on ([`keeps`] lets them go).
    pub(super) fn reconnect_keep(
        &mut self,
        app: &crate::app::App,
        plan: &LaunchPlan,
        password: &str,
    ) {
        self.resume.begun =
            Self::reconnect_on(app).then(|| (plan.clone(), Secret(password.to_owned())));
        self.resume.stage = Some(Stage::SigningIn);
        self.resume.noticed = false;
    }

    /// The session is over for good: nothing is tried, and nothing of it is kept.
    pub(super) fn reconnect_forget(&mut self, app: &mut crate::app::App) {
        self.resume.machine.clear();
        self.resume.begun = None;
        self.resume.typed = None;
        self.resume.stage = None;
        self.resume.character = None;
        self.restore_auto_login(app);
        if let Some(h) = crate::plugins::host_mut(app) {
            h.hold_automation_at_login(None);
        }
    }

    /// What the reconnect box says this frame.
    pub(super) fn reconnect_box(&self) -> Option<ReconnectBox> {
        let now = self.reconnect_now();
        self.resume.machine.words(now).map(|w| ReconnectBox {
            title: w.title.to_owned(),
            text: w.text,
            trying: w.trying,
            try_now: w.try_now,
        })
    }

    /// A button of the reconnect box.
    pub(super) fn reconnect_ask(&mut self, app: &mut crate::app::App, ask: ReconnectAsk) {
        match ask {
            ReconnectAsk::TryNow => {
                let now = self.reconnect_now();
                self.resume.machine.try_now(now);
            }
            ReconnectAsk::Cancel | ReconnectAsk::Close => {
                tracing::info!("reconnecting ended by the player ({ask:?})");
                self.reconnect_forget(app);
                app.end_session();
                self.session = None;
                self.refused = None;
            }
        }
    }

    /// Whether the player has reconnecting on.
    fn reconnect_on(app: &crate::app::App) -> bool {
        app.shell().horizon().is_none_or(|h| h.ui.options.reconnect)
    }

    /// The game's sentence for the session's end: its token's row in the disconnect table, or
    /// the notice's own words.
    fn reason(app: &crate::app::App) -> String {
        let Some(token) = app.host_state().error.clone() else {
            return "The connection to the server was lost.".to_owned();
        };
        let hash = pyreal_primitives::num::hash::str_hash(token.as_bytes());
        pyreal_client_runtime::connect_failure::resolve_row(
            &*app.store,
            pyreal_client_contract::disconnect::STRING_TABLE_ENUM,
            hash,
        )
        .1
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(token)
    }

    /// One frame of reconnecting: `ended` and `refusal` are a sign-in that failed before its
    /// link was up.
    pub(super) fn reconnect_step(
        &mut self,
        app: &mut crate::app::App,
        ended: Option<&str>,
        refusal: Option<NetErrorCode>,
    ) {
        let now = self.reconnect_now();
        let wall = std::time::SystemTime::now();
        let gap = self
            .resume
            .last_wall
            .replace(wall)
            .and_then(|last| wall.duration_since(last).ok())
            .map_or(0.0, |d| d.as_secs_f64());
        let up = app.in_session();
        let notice = app.host_state().disconnect.clone();
        let whole = up && notice.is_none();
        if whole {
            self.sample(app);
        }
        let on = Self::reconnect_on(app) && self.resume.allowed;
        // A server gone quiet in the world, or silent after the computer slept, is a lost link.
        // Before the world the game's own waits stand.
        if on && whole && self.resume.stage == Some(Stage::InWorld) {
            let limit = self.resume.quiet_limit.unwrap_or(QUIET_LIMIT);
            let quiet = app.server_quiet();
            if let Some(lost) = self.resume.watch.step_within(now, gap, quiet, limit) {
                self.resume.slept = lost == Lost::AfterSleep;
                app.link_lost();
            }
        } else {
            self.resume.watch = LinkWatch::default();
        }
        // The session's end, once.
        let ending = match (&notice, ended) {
            (Some(n), _) if !self.resume.noticed => {
                self.resume.noticed = true;
                let slept = std::mem::take(&mut self.resume.slept);
                Some((ending_of(n, slept), Self::reason(app)))
            }
            (None, Some(text)) => Some((
                refusal.map_or(Ending::Unanswered, sign_in_ending),
                text.to_owned(),
            )),
            _ => None,
        };
        if let Some((ending, reason)) = ending {
            if on || self.resume.machine.trying() {
                self.reconnect_lost(app, now, ending, reason);
            }
        }
        let stage = whole.then(|| stage_of(&app.host_state().phase)).flatten();
        let listed = self
            .resume
            .machine
            .target()
            .character
            .as_deref()
            .is_some_and(|name| {
                app.host_state()
                    .character_set
                    .as_ref()
                    .is_some_and(|set| set.named(name).is_some())
            });
        match self.resume.machine.tick(now, At { up, stage, listed }) {
            Some(Do::EndSession) => {
                app.end_session();
                self.resume.typed = self.session.take().and_then(|(_, typed)| typed);
            }
            Some(Do::SignIn) => self.reconnect_sign_in(app, now),
            Some(Do::EnterAgain) => {
                self.resume.noticed = false;
                if !app.enter_world_again() {
                    tracing::warn!("the entry could not be asked for again");
                }
            }
            Some(Do::Restored) => {
                tracing::info!("the session is restored");
                self.restore_auto_login(app);
            }
            None => {}
        }
        // What a try would sign in with is kept no longer than a try could come.
        let on = Self::reconnect_on(app);
        if !keeps(self.resume.machine.trying(), whole, on, self.resume.allowed) {
            self.resume.begun = None;
        }
        if self.resume.machine.trying() {
            // The box says it.
            self.message = None;
            self.refused = None;
        }
    }

    /// The session as it stands whole, for what a loss restores.
    fn sample(&mut self, app: &mut crate::app::App) {
        let hs = app.host_state();
        let stage = stage_of(&hs.phase);
        let character = hs.entered_character.clone();
        let world = hs.world_name.clone();
        let dreamweave = pyreal_client_runtime::known_servers::identify(
            &app.config().known_servers,
            &app.config().host,
            world.as_deref(),
        )
        .is_some_and(|s| s.id == "dreamweave");
        let r = &mut self.resume;
        r.noticed = false;
        r.stage = stage;
        r.dreamweave = dreamweave;
        if matches!(stage, Some(Stage::Entering | Stage::InWorld)) {
            r.character = character;
        }
        let in_world = stage == Some(Stage::InWorld);
        match crate::plugins::host_mut(app) {
            Some(h) => {
                r.allowed = h.policy().allows_feature(FEATURE);
                r.bots_limited = bots_limited(h.policy());
                if in_world {
                    r.macro_ran = h
                        .automation()
                        .is_some_and(|n| n.engine.phase() == pyreal_automation::Phase::Running);
                }
            }
            None => {
                r.allowed = true;
                r.bots_limited = false;
                r.macro_ran = false;
            }
        }
        r.allowed &= !r.refused_by_test;
    }

    /// An ending handed to the rules, with what the session was.
    fn reconnect_lost(
        &mut self,
        app: &mut crate::app::App,
        now: f64,
        ending: Ending,
        reason: String,
    ) {
        let r = &mut self.resume;
        let stage = r.stage.unwrap_or(Stage::SigningIn);
        let world = r
            .begun
            .as_ref()
            .map(|(plan, _)| plan.world_name.clone())
            .unwrap_or_default();
        let target = Target {
            world,
            character: matches!(stage, Stage::Entering | Stage::InWorld)
                .then(|| r.character.clone())
                .flatten(),
            dreamweave: r.dreamweave,
        };
        let said = Said {
            reason,
            line: app.host_state().disconnect_line.clone(),
        };
        let was_trying = r.machine.trying();
        let verdict = r.machine.lost(now, ending, stage, &target, said);
        tracing::info!("the session ended ({ending:?} at {stage:?}): {verdict:?}");
        if r.machine.trying() && r.begun.is_none() {
            // Nothing to sign in again with.
            r.machine.clear();
        }
        if was_trying && !r.machine.trying() {
            // It gave up: the settings go back, and what it kept goes.
            self.resume.begun = None;
            self.restore_auto_login(app);
            if let Some(h) = crate::plugins::host_mut(app) {
                h.hold_automation_at_login(None);
            }
        }
    }

    /// A try's sign-in, from the plan and password the session began with.
    fn reconnect_sign_in(&mut self, app: &mut crate::app::App, now: f64) {
        let Some((plan, password)) = self.resume.begun.as_ref() else {
            self.resume.machine.clear();
            return;
        };
        let plan = plan.clone();
        let start = super::session_start(&plan, &password.0);
        let target = self.resume.machine.target().clone();
        if let Some(name) = target.character.as_deref() {
            self.enter_as(app, name);
            let hold = holds_automation(self.resume.macro_ran, self.resume.bots_limited);
            if let Some(h) = crate::plugins::host_mut(app) {
                h.hold_automation_at_login(hold.then(|| AUTOMATION_HELD.to_owned()));
            }
        }
        tracing::info!("signing in again: {}", plan.redacted());
        self.last_address = format!("{}:{}", plan.host, plan.port);
        match self.begin(app, &start) {
            Ok(()) => {
                self.session = Some((plan, self.resume.typed.take()));
                self.resume.stage = Some(Stage::SigningIn);
                self.resume.noticed = false;
            }
            Err(e) => {
                tracing::warn!("{e}");
                self.reconnect_lost(app, now, Ending::Unanswered, e);
            }
        }
    }

    /// Have the interface enter the world as `name` once the character list comes.
    fn enter_as(&mut self, app: &mut crate::app::App, name: &str) {
        let Some(h) = app.shell_mut().horizon_mut() else {
            return;
        };
        let o = &mut h.ui.options;
        if self.resume.kept_options.is_none() {
            self.resume.kept_options = Some(AutoLogin {
                on: o.auto_login,
                only_named: o.only_named,
                immediate: o.immediate_entry,
                character: o.start_character.clone(),
            });
        }
        o.auto_login = true;
        o.only_named = true;
        o.immediate_entry = true;
        o.start_character = Some(name.to_owned());
    }

    /// The interface's automatic log-in back as the player had it.
    fn restore_auto_login(&mut self, app: &mut crate::app::App) {
        let Some(kept) = self.resume.kept_options.take() else {
            return;
        };
        if let Some(h) = app.shell_mut().horizon_mut() {
            let o = &mut h.ui.options;
            o.auto_login = kept.on;
            o.only_named = kept.only_named;
            o.immediate_entry = kept.immediate;
            o.start_character = kept.character;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_with_any_bot_rule_short_of_allow_limits_bots() {
        let free = WorldPolicy::unpublished();
        assert!(!bots_limited(&free));
        let mut attended = free.clone();
        attended
            .bots
            .rules
            .insert("combat".into(), BotRule::Attended);
        assert!(bots_limited(&attended));
        let mut hours = free.clone();
        hours.bots.max_session_hours = 8;
        assert!(bots_limited(&hours));
        let mut domains = free.clone();
        domains.default = DomainRule::InteractiveOnly;
        assert!(bots_limited(&domains));
        // One character at a time says nothing of what one character may run.
        let mut one = free;
        one.bots.rules.insert("multi_client".into(), BotRule::Deny);
        assert!(!bots_limited(&one));
    }

    #[test]
    fn an_unanswered_sign_in_is_tried_again_and_a_refused_one_is_not() {
        assert_eq!(
            sign_in_ending(NetErrorCode::ClientTimedOutServer),
            Ending::Unanswered
        );
        assert_eq!(
            sign_in_ending(NetErrorCode::BadServerAddress),
            Ending::Unanswered
        );
        for refused in [
            NetErrorCode::NetVersionMismatch,
            NetErrorCode::ServerFull,
            NetErrorCode::AccountAuthenticationFailed,
            NetErrorCode::InsufficientPrivilege,
        ] {
            assert_eq!(sign_in_ending(refused), Ending::Refused);
        }
    }

    #[test]
    fn a_session_end_notice_reads_as_the_rules_ending() {
        assert_eq!(
            ending_of(&DisconnectNotice::ServerDied, false),
            Ending::LinkLost
        );
        assert_eq!(
            ending_of(&DisconnectNotice::ServerDied, true),
            Ending::LinkLostAsleep
        );
        assert_eq!(
            ending_of(&DisconnectNotice::CharacterError(13), false),
            Ending::CharacterError(13)
        );
        assert_eq!(
            ending_of(&DisconnectNotice::Booted(None), false),
            Ending::Booted
        );
        let banned = DisconnectNotice::Banned {
            expiry: 0,
            reason: String::new(),
        };
        assert_eq!(ending_of(&banned, false), Ending::Banned);
        assert_eq!(
            ending_of(&DisconnectNotice::OverlayRefused("no".into()), false),
            Ending::Other
        );
    }

    #[test]
    fn a_log_off_the_player_asked_for_stands_at_character_select() {
        assert_eq!(
            stage_of(&GamePhase::LoggingOff),
            Some(Stage::CharacterSelect)
        );
        assert_eq!(stage_of(&GamePhase::InWorld), Some(Stage::InWorld));
        assert_eq!(stage_of(&GamePhase::Connecting), Some(Stage::SigningIn));
        assert_eq!(
            stage_of(&GamePhase::Disconnected(DisconnectNotice::ServerDied)),
            None
        );
    }

    #[test]
    fn the_password_is_kept_only_through_a_try_or_while_reconnecting_may_come() {
        // A session up, the option on, the world allowing it.
        assert!(keeps(false, true, true, true));
        // The option off, or the world refusing, or the session over with nothing tried.
        assert!(!keeps(false, true, false, true));
        assert!(!keeps(false, true, true, false));
        assert!(!keeps(false, false, true, true));
        // A try keeps it whatever else, since its sessions come and go.
        assert!(keeps(true, false, false, false));
    }

    #[test]
    fn both_boxes_word_the_servers_last_line_alike() {
        assert_eq!(
            pyreal_launch::reconnect::last_line_words(" Going down. "),
            pyreal_client_contract::disconnect::last_line_words(" Going down. ")
        );
    }
}
