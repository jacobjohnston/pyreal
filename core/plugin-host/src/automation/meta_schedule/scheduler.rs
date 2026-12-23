//! RynthAi's Meta Manager decision (`MetaScheduler`), with its rules, the quest table read from
//! `/myquests`, and which meta to load when. Nothing here touches the game. The clock is passed
//! in as Unix milliseconds, and [`Scheduler::tick`] says what the host should do now.

use std::collections::{BTreeMap, BTreeSet};

use super::my_quests::{self, MyQuestsEntry, MyQuestsLine};

/// How long after the last line of an answer it counts as whole, in milliseconds.
pub const REPLY_SILENCE_MS: i64 = 1500;
/// How long a poll waits for any answer before it gives up, in milliseconds.
pub const REPLY_TIMEOUT_MS: i64 = 15_000;
/// How long after a poll the host may still hand back its own `/myquests` as a line sent.
pub const OWN_ECHO_MS: i64 = 5000;

/// A never-done quest's ready time in the view, which is fixed so the view only changes on events.
const NEVER_DONE_READY_AT: i64 = 1;

/// What makes a rule due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trigger {
    /// The named quest's `/myquests` timer has run out, or it has never been done.
    #[default]
    QuestReady,
    /// The current meta has been loaded for the rule's minutes.
    AfterMinutesOnMeta,
    /// The rule's minutes since the manager was switched on or the rule last fired.
    EveryMinutes,
    /// A countdown the player starts has run out.
    Countdown,
}

impl Trigger {
    /// RynthAi's number for it, as its panel and settings file give it.
    #[must_use]
    pub const fn number(self) -> i64 {
        match self {
            Self::QuestReady => 0,
            Self::AfterMinutesOnMeta => 1,
            Self::EveryMinutes => 2,
            Self::Countdown => 3,
        }
    }

    /// The trigger of RynthAi's number. Any other number is a quest rule, as RynthAi reads it.
    #[must_use]
    pub const fn from_number(n: i64) -> Self {
        match n {
            1 => Self::AfterMinutesOnMeta,
            2 => Self::EveryMinutes,
            3 => Self::Countdown,
            _ => Self::QuestReady,
        }
    }

    /// The word the settings file keeps it as.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::QuestReady => "quest_ready",
            Self::AfterMinutesOnMeta => "after_minutes_on_meta",
            Self::EveryMinutes => "every_minutes",
            Self::Countdown => "countdown",
        }
    }

    /// The trigger of a word the settings file keeps.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [
            Self::QuestReady,
            Self::AfterMinutesOnMeta,
            Self::EveryMinutes,
            Self::Countdown,
        ]
        .into_iter()
        .find(|t| t.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// One rule's settings, as they are kept and as the panel sends them with `mm_add` and
/// `mm_update`. When the trigger fires, the meta is loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleSettings {
    pub enabled: bool,
    pub trigger: Trigger,
    /// For a quest rule, the quest's name as `/myquests` prints it. Case is ignored.
    pub quest: String,
    /// The time triggers' minutes.
    pub minutes: f64,
    /// The meta to load, a file in the Meta folder. With no extension `.af` is tried, then `.met`.
    pub meta: String,
    /// The rule fires only while this meta is loaded (its name, extension ignored). Empty for any.
    pub only_on_meta: String,
    /// A rule that does not repeat fires once, then stays fired until it is re-armed.
    pub repeat: bool,
    /// A rule that does not repeat has fired.
    pub fired: bool,
    /// When the countdown ends, in Unix milliseconds, 0 when none runs. Kept, so a countdown
    /// outlasts a log out.
    pub countdown_ends_unix_ms: i64,
}

impl Default for RuleSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger: Trigger::QuestReady,
            quest: String::new(),
            minutes: 30.0,
            meta: String::new(),
            only_on_meta: String::new(),
            repeat: true,
            fired: false,
            countdown_ends_unix_ms: 0,
        }
    }
}

/// A rule with what the session keeps of it besides its settings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rule {
    pub s: RuleSettings,
    /// A repeating quest rule fired and its quest is still ready, so it holds first place.
    pub latched: bool,
    pub every_anchor_ms: Option<i64>,
    pub fire_count: u32,
    pub last_fired_ms: Option<i64>,
    /// Why the last load failed. The rule is passed over until it is re-armed or edited.
    pub error: String,
}

impl Rule {
    /// A rule of these settings, its session's state fresh.
    #[must_use]
    pub fn of(s: RuleSettings) -> Self {
        Self {
            s,
            ..Self::default()
        }
    }
}

/// Everything the manager keeps per character.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub poll_minutes: i32,
    pub max_wait_seconds: i32,
    pub min_gap_seconds: i32,
    pub allow_while_stopped: bool,
    pub rules: Vec<Rule>,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            poll_minutes: 5,
            max_wait_seconds: 60,
            min_gap_seconds: 30,
            allow_while_stopped: false,
            rules: Vec::new(),
        }
    }
}

/// What the bot is doing this tick, gathered by the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inputs<'a> {
    pub in_world: bool,
    /// The run is going (RynthAi's macro running).
    pub macro_running: bool,
    /// The chosen meta's file, empty for none.
    pub current_meta: &'a str,
    /// Why a switch must wait now, none when it is safe.
    pub blocker: Option<&'a str>,
    /// A chat line can be sent.
    pub can_poll: bool,
    /// Why the manager does nothing now (RynthSuite off, a pause, a stop), none when it may act.
    pub held: Option<&'a str>,
}

/// What the host must do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send `/myquests`.
    SendPoll,
    /// Load `meta` for the rule at `rule`. `reason` is RynthAi's whole reason, `why` the trigger's
    /// part of it, and `waited_for` what the switch stopped waiting for.
    LoadMeta {
        rule: usize,
        meta: String,
        reason: String,
        why: String,
        waited_for: Option<String>,
    },
}

/// What the quest table says of a quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestState {
    /// No answer has said yet.
    Unknown,
    Ready,
    Waiting,
    /// It reached its solve limit.
    Never,
}

/// When a rule is due, as the view gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Not known yet, or nothing runs (a countdown not started).
    Unknown,
    Never,
    /// At this time, in Unix milliseconds.
    At(i64),
}

/// Whose `/myquests` answer is coming in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Owner {
    #[default]
    None,
    /// The manager's own poll, whose lines are hidden.
    Ours,
    /// Someone else asked, and its lines show.
    Shown,
}

/// The manager's rules and its read of the quests.
#[derive(Debug, Clone, Default)]
pub struct Scheduler {
    config: ScheduleConfig,
    /// The quests by name in lower case.
    quests: BTreeMap<String, MyQuestsEntry>,
    /// A whole answer was read, so a quest missing from it was never done.
    have_full_list: bool,
    /// The last poll sent, or the last whole answer someone else asked for.
    last_poll_ms: Option<i64>,
    server_disabled: bool,
    owner: Owner,
    query_sent_ms: i64,
    last_reply_line_ms: i64,
    got_reply_line: bool,
    seen_this_reply: BTreeSet<String>,
    expect_own_echo: bool,
    pending_rule: Option<usize>,
    pending_since_ms: i64,
    wait_reason: String,
    last_switch_ms: Option<i64>,
    last_meta: String,
    meta_since_ms: Option<i64>,
    dirty: bool,
    last_switch_text: String,
    /// The last tick's time, to tell when the clock was set back.
    last_tick_ms: Option<i64>,
}

/// The poll's minutes within RynthAi's range, 1 to 1440.
#[must_use]
pub fn clamp_poll(minutes: i32) -> i32 {
    minutes.clamp(1, 1440)
}

fn sanitize(r: &mut RuleSettings) {
    r.quest = r.quest.trim().to_owned();
    r.meta = r.meta.trim().to_owned();
    r.only_on_meta = r.only_on_meta.trim().to_owned();
    if r.minutes.is_nan() || r.minutes < 0.0 {
        r.minutes = 0.0;
    }
    if r.minutes > 100_000.0 {
        r.minutes = 100_000.0;
    }
}

/// A file's name without its folder or its extension, as .NET's `GetFileNameWithoutExtension`.
fn stem(path: &str) -> &str {
    let name = file_name(path);
    name.rfind('.').map_or(name, |dot| &name[..dot])
}

/// A file's name without its folder.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn ci_eq(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// RynthAi's "0.##" for minutes.
#[must_use]
pub fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// A span in RynthAi's short words, such as 12s, 4m 05s, 3h 20m or 2d 4h.
#[must_use]
pub fn ago(ms: i64) -> String {
    let secs = ms.max(0) / 1000;
    if secs >= 86_400 {
        format!("{}d {}h", secs / 86_400, (secs / 3600) % 24)
    } else if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, (secs / 60) % 60)
    } else if secs >= 60 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

/// The only-on filter. Empty matches anything, and names compare without their extension,
/// ignoring case.
#[must_use]
pub fn meta_matches(only_on: &str, current_meta: &str) -> bool {
    if only_on.trim().is_empty() {
        return true;
    }
    if current_meta.is_empty() {
        return false;
    }
    ci_eq(stem(only_on.trim()), stem(current_meta))
}

/// RynthAi's reason a rule fired, as the last switch shows it.
#[must_use]
pub fn reason_text(r: &RuleSettings, current_meta: &str) -> String {
    match r.trigger {
        Trigger::QuestReady => format!("quest {} ready", r.quest),
        Trigger::AfterMinutesOnMeta => format!(
            "{} min on {}",
            num(r.minutes),
            if current_meta.is_empty() {
                "no meta"
            } else {
                file_name(current_meta)
            }
        ),
        Trigger::EveryMinutes => format!("every {} min", num(r.minutes)),
        Trigger::Countdown => format!("{} min countdown done", num(r.minutes)),
    }
}

/// RynthAi's words for a rule's trigger.
#[must_use]
pub fn trigger_text(r: &RuleSettings) -> String {
    match r.trigger {
        Trigger::QuestReady => format!(
            "quest {} ready",
            if r.quest.is_empty() { "?" } else { &r.quest }
        ),
        Trigger::AfterMinutesOnMeta => format!("after {} min on the meta", num(r.minutes)),
        Trigger::EveryMinutes => format!("every {} min", num(r.minutes)),
        Trigger::Countdown => format!("countdown {} min", num(r.minutes)),
    }
}

/// Minutes as whole milliseconds, the fraction dropped as RynthAi's cast drops it.
fn minutes_ms(minutes: f64) -> i64 {
    pyreal_primitives::num::to_i64_f64(minutes * 60_000.0)
}

#[allow(clippy::cast_precision_loss)]
fn as_minutes(ms: i64) -> f64 {
    ms as f64 / 60_000.0
}

#[allow(clippy::cast_precision_loss)]
fn as_seconds(ms: i64) -> f64 {
    ms as f64 / 1000.0
}

impl Scheduler {
    /// The settings in force.
    #[must_use]
    pub const fn config(&self) -> &ScheduleConfig {
        &self.config
    }

    #[must_use]
    pub fn last_switch_text(&self) -> &str {
        &self.last_switch_text
    }

    #[must_use]
    pub const fn pending_rule(&self) -> Option<usize> {
        self.pending_rule
    }

    #[must_use]
    pub fn wait_reason(&self) -> &str {
        &self.wait_reason
    }

    #[must_use]
    pub const fn server_disabled(&self) -> bool {
        self.server_disabled
    }

    #[must_use]
    pub const fn have_quest_list(&self) -> bool {
        self.have_full_list
    }

    #[must_use]
    pub fn quest_count(&self) -> usize {
        self.quests.len()
    }

    #[must_use]
    pub const fn last_poll_ms(&self) -> Option<i64> {
        self.last_poll_ms
    }

    /// The manager's own poll is waiting for its answer.
    #[must_use]
    pub fn poll_in_flight(&self) -> bool {
        self.owner == Owner::Ours
    }

    #[must_use]
    pub const fn last_switch_ms(&self) -> Option<i64> {
        self.last_switch_ms
    }

    /// True once after the kept settings changed by a one-shot firing, a countdown or an edit.
    pub fn consume_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// The kept settings, read at login, each brought within its range.
    pub fn load(&mut self, cfg: ScheduleConfig) {
        self.config = cfg;
        self.config.poll_minutes = clamp_poll(self.config.poll_minutes);
        self.config.max_wait_seconds = self.config.max_wait_seconds.clamp(0, 3600);
        self.config.min_gap_seconds = self.config.min_gap_seconds.clamp(0, 3600);
        for r in &mut self.config.rules {
            sanitize(&mut r.s);
        }
        self.pending_rule = None;
        self.wait_reason.clear();
        self.dirty = false;
    }

    pub fn set_enabled(&mut self, on: bool) {
        if self.config.enabled == on {
            return;
        }
        self.config.enabled = on;
        if on {
            // Try again, since the server may have turned it on.
            self.server_disabled = false;
            for r in &mut self.config.rules {
                r.every_anchor_ms = None;
            }
        }
        self.pending_rule = None;
        self.wait_reason.clear();
        self.dirty = true;
    }

    pub fn set_poll_minutes(&mut self, m: i32) {
        self.config.poll_minutes = clamp_poll(m);
        self.dirty = true;
    }

    pub fn set_max_wait_seconds(&mut self, s: i32) {
        self.config.max_wait_seconds = s.clamp(0, 3600);
        self.dirty = true;
    }

    pub fn set_min_gap_seconds(&mut self, s: i32) {
        self.config.min_gap_seconds = s.clamp(0, 3600);
        self.dirty = true;
    }

    pub fn set_allow_while_stopped(&mut self, on: bool) {
        self.config.allow_while_stopped = on;
        self.dirty = true;
    }

    pub fn add_rule(&mut self, rule: &RuleSettings) {
        let mut s = rule.clone();
        s.fired = false;
        sanitize(&mut s);
        self.config.rules.push(Rule::of(s));
        self.pending_rule = None;
        self.dirty = true;
    }

    /// The rule at `index` takes these settings. An edit re-arms it, and a running countdown
    /// keeps running.
    pub fn update_rule(&mut self, index: usize, rule: &RuleSettings) -> bool {
        let Some(old) = self.config.rules.get(index) else {
            return false;
        };
        let mut s = rule.clone();
        s.fired = false;
        s.countdown_ends_unix_ms =
            if s.trigger == Trigger::Countdown && old.s.trigger == Trigger::Countdown {
                old.s.countdown_ends_unix_ms
            } else {
                0
            };
        sanitize(&mut s);
        self.config.rules[index] = Rule::of(s);
        self.pending_rule = None;
        self.dirty = true;
        true
    }

    pub fn delete_rule(&mut self, index: usize) -> bool {
        if index >= self.config.rules.len() {
            return false;
        }
        self.config.rules.remove(index);
        self.pending_rule = None;
        self.dirty = true;
        true
    }

    /// The rule at `index` changes places with the one above it (`direction` below 0) or below it.
    pub fn move_rule(&mut self, index: usize, direction: i32) -> bool {
        let n = self.config.rules.len();
        let Some(other) = index.checked_add_signed(direction.signum() as isize) else {
            return false;
        };
        if index >= n || other >= n {
            return false;
        }
        self.config.rules.swap(index, other);
        self.pending_rule = None;
        self.dirty = true;
        true
    }

    pub fn set_rule_enabled(&mut self, index: usize, on: bool) -> bool {
        let Some(r) = self.config.rules.get_mut(index) else {
            return false;
        };
        r.s.enabled = on;
        self.pending_rule = None;
        self.dirty = true;
        true
    }

    /// Start the countdown of the rule at `index`, for its own minutes or for `minutes`.
    pub fn start_countdown(&mut self, index: usize, minutes: Option<f64>, now: i64) -> bool {
        let Some(r) = self.config.rules.get_mut(index) else {
            return false;
        };
        if r.s.trigger != Trigger::Countdown {
            return false;
        }
        let m = minutes.filter(|m| *m > 0.0).unwrap_or(r.s.minutes);
        r.s.countdown_ends_unix_ms = now.saturating_add(minutes_ms(m));
        r.s.fired = false;
        r.error.clear();
        self.dirty = true;
        true
    }

    pub fn stop_countdown(&mut self, index: usize) -> bool {
        let Some(r) = self.config.rules.get_mut(index) else {
            return false;
        };
        if r.s.countdown_ends_unix_ms == 0 {
            return false;
        }
        r.s.countdown_ends_unix_ms = 0;
        self.dirty = true;
        true
    }

    /// Re-arm a rule, so it is not fired, not holding, has no error, and its every-N timer starts
    /// again.
    pub fn reset_rule(&mut self, index: usize) -> bool {
        let Some(r) = self.config.rules.get_mut(index) else {
            return false;
        };
        r.s.fired = false;
        r.latched = false;
        r.error.clear();
        r.every_anchor_ms = None;
        self.pending_rule = None;
        self.dirty = true;
        true
    }

    /// The next tick sends `/myquests`, if the manager is on and the character in the world.
    pub fn request_poll(&mut self) {
        self.last_poll_ms = None;
    }

    /// A rule on that waits for a named quest and can still fire.
    #[must_use]
    pub fn has_quest_rules(&self) -> bool {
        self.config.rules.iter().any(|r| {
            r.s.enabled
                && r.s.trigger == Trigger::QuestReady
                && !(r.s.fired && !r.s.repeat)
                && !r.s.quest.is_empty()
        })
    }

    // ── /myquests answers ──────────────────────────────────────────────────────────────────

    /// A `/myquests` went out as a line sent, typed or sent by a script or another plugin, or the
    /// manager's own poll coming back. Its answer shows, unless it is the echo of the poll just
    /// sent.
    pub fn note_typed_query(&mut self, now: i64) {
        if self.expect_own_echo && now - self.query_sent_ms <= OWN_ECHO_MS {
            self.expect_own_echo = false;
            return;
        }
        self.note_shown_query(now);
    }

    /// Someone other than the manager asked, so that answer is not hidden.
    pub fn note_shown_query(&mut self, now: i64) {
        if self.owner == Owner::None {
            self.seen_this_reply.clear();
            self.got_reply_line = false;
        }
        // A question on top of ours shows the rest of the lines.
        self.owner = Owner::Shown;
        self.query_sent_ms = now;
        self.expect_own_echo = false;
    }

    fn begin_own_poll(&mut self, now: i64) {
        self.owner = Owner::Ours;
        self.query_sent_ms = now;
        self.got_reply_line = false;
        self.seen_this_reply.clear();
        self.expect_own_echo = true;
        self.last_poll_ms = Some(now);
    }

    /// Every chat line comes here. Whether to hide it, because it answers the manager's own poll.
    pub fn on_chat_line(&mut self, text: &str, now: i64) -> bool {
        let Some(line) = my_quests::parse(text) else {
            return false;
        };
        let eat = self.owner == Owner::Ours;
        match line {
            MyQuestsLine::Quest(entry) => {
                let key = entry.name.to_lowercase();
                if self.owner != Owner::None {
                    self.seen_this_reply.insert(key.clone());
                    self.got_reply_line = true;
                    self.last_reply_line_ms = now;
                }
                self.quests.insert(key, entry);
            }
            MyQuestsLine::Empty => {
                self.quests.clear();
                self.have_full_list = true;
                // Someone else's whole list counts as a poll.
                if self.owner != Owner::Ours {
                    self.last_poll_ms = Some(now);
                }
                self.owner = Owner::None;
            }
            MyQuestsLine::Disabled => {
                self.server_disabled = true;
                self.owner = Owner::None;
            }
            MyQuestsLine::RateLimited => self.owner = Owner::None,
        }
        eat
    }

    fn tick_reply(&mut self, now: i64) {
        if self.owner == Owner::None {
            return;
        }
        if self.got_reply_line {
            if now - self.last_reply_line_ms >= REPLY_SILENCE_MS {
                // The whole list came, so a quest that is not in it has never been done.
                let seen = &self.seen_this_reply;
                self.quests.retain(|k, _| seen.contains(k));
                self.have_full_list = true;
                // The manager's polls keep their send time for a steady interval, and someone
                // else's whole list counts as a poll.
                if self.owner != Owner::Ours {
                    self.last_poll_ms = Some(now);
                }
                self.owner = Owner::None;
            }
        } else if now - self.query_sent_ms >= REPLY_TIMEOUT_MS {
            // Nothing came back. The next poll tries again.
            self.owner = Owner::None;
        }
        if self.expect_own_echo && now - self.query_sent_ms > OWN_ECHO_MS {
            self.expect_own_echo = false;
        }
    }

    /// The quest's state, and when it is ready (None when not known or never done).
    #[must_use]
    pub fn quest_state(&self, quest: &str, now: i64) -> (QuestState, Option<i64>) {
        if quest.trim().is_empty() {
            return (QuestState::Unknown, None);
        }
        if let Some(e) = self.quests.get(&quest.trim().to_lowercase()) {
            return match e.ready_at_ms() {
                None => (QuestState::Never, None),
                Some(at) if now >= at => (QuestState::Ready, Some(at)),
                Some(at) => (QuestState::Waiting, Some(at)),
            };
        }
        // Not in a whole list means never done, so it can be solved now (as ACE has it).
        if self.have_full_list {
            (QuestState::Ready, None)
        } else {
            (QuestState::Unknown, None)
        }
    }

    // ── The tick ───────────────────────────────────────────────────────────────────────────

    /// The clock was set back: the times counted from go back with it and a short wait starts
    /// again, so nothing waits until the clock is where it was. A countdown ends at the time it
    /// shows.
    fn follow_clock(&mut self, now: i64) {
        let back = self.last_tick_ms.map_or(0, |was| was.saturating_sub(now));
        self.last_tick_ms = Some(now);
        if back <= 0 {
            return;
        }
        for t in [
            &mut self.query_sent_ms,
            &mut self.last_reply_line_ms,
            &mut self.pending_since_ms,
        ] {
            *t = (*t).min(now);
        }
        let rules = self.config.rules.iter_mut();
        for t in [
            &mut self.last_poll_ms,
            &mut self.last_switch_ms,
            &mut self.meta_since_ms,
        ]
        .into_iter()
        .chain(rules.flat_map(|r| [&mut r.every_anchor_ms, &mut r.last_fired_ms]))
        {
            *t = t.map(|t| t.saturating_sub(back));
        }
    }

    /// What to do now.
    pub fn tick(&mut self, now: i64, inputs: &Inputs<'_>) -> Action {
        self.follow_clock(now);
        let current = inputs.current_meta;
        if self.meta_since_ms.is_none() || !ci_eq(current, &self.last_meta) {
            current.clone_into(&mut self.last_meta);
            self.meta_since_ms = Some(now);
        }

        self.tick_reply(now);

        if !self.config.enabled {
            self.pending_rule = None;
            self.wait_reason.clear();
            return Action::None;
        }

        for r in &mut self.config.rules {
            if r.s.trigger == Trigger::EveryMinutes && r.every_anchor_ms.is_none() {
                r.every_anchor_ms = Some(now);
            }
        }

        let poll_due = self.last_poll_ms.is_none_or(|at| {
            as_minutes(now - at) >= f64::from(clamp_poll(self.config.poll_minutes))
        });
        if inputs.in_world
            && inputs.can_poll
            && inputs.held.is_none()
            && !self.server_disabled
            && self.owner == Owner::None
            && self.has_quest_rules()
            && poll_due
        {
            self.begin_own_poll(now);
            return Action::SendPoll;
        }

        // A repeating quest rule that fired is armed again once its quest is seen waiting.
        for i in 0..self.config.rules.len() {
            if self.config.rules[i].latched {
                let (state, _) = self.quest_state(&self.config.rules[i].s.quest, now);
                if matches!(state, QuestState::Waiting | QuestState::Never) {
                    self.config.rules[i].latched = false;
                }
            }
        }

        let win = self.find_winner(now, current);
        if win != self.pending_rule {
            self.pending_rule = win;
            self.pending_since_ms = now;
        }
        let Some(win) = win else {
            self.wait_reason.clear();
            return Action::None;
        };

        if !inputs.in_world {
            "not in world".clone_into(&mut self.wait_reason);
            self.pending_since_ms = now;
            return Action::None;
        }
        if let Some(h) = inputs.held {
            h.clone_into(&mut self.wait_reason);
            self.pending_since_ms = now;
            return Action::None;
        }
        if !inputs.macro_running && !self.config.allow_while_stopped {
            "macro stopped".clone_into(&mut self.wait_reason);
            // The wait's cap counts only while the run goes.
            self.pending_since_ms = now;
            return Action::None;
        }
        let gap_ends = self
            .last_switch_ms
            .map(|t| t.saturating_add(i64::from(self.config.min_gap_seconds) * 1000));
        if gap_ends.is_some_and(|g| now < g) {
            "minimum gap".clone_into(&mut self.wait_reason);
            return Action::None;
        }
        // The wait for a safe switch starts when the rule won or the gap ended, whichever is later.
        let wait_start = gap_ends.map_or(self.pending_since_ms, |g| g.max(self.pending_since_ms));
        let capped = as_seconds(now - wait_start) >= f64::from(self.config.max_wait_seconds);
        if let Some(b) = inputs.blocker {
            if !capped {
                b.clone_into(&mut self.wait_reason);
                return Action::None;
            }
        }

        let why = reason_text(&self.config.rules[win].s, current);
        let mut reason = why.clone();
        if let Some(b) = inputs.blocker {
            reason += &format!("; waited {} s for {b}", self.config.max_wait_seconds);
        }
        self.mark_fired(win, now, &reason);
        Action::LoadMeta {
            rule: win,
            meta: self.config.rules[win].s.meta.clone(),
            reason,
            why,
            waited_for: inputs.blocker.map(str::to_owned),
        }
    }

    /// The meta could not be loaded. The rule shows why and is passed over until it is re-armed
    /// or edited.
    pub fn report_load_failed(&mut self, index: usize, error: &str) {
        let Some(r) = self.config.rules.get_mut(index) else {
            return;
        };
        r.error = if error.is_empty() {
            "load failed".to_owned()
        } else {
            error.to_owned()
        };
        self.last_switch_text = format!("failed: {} ({})", r.s.meta, r.error);
    }

    /// The first due rule, top to bottom. A repeating quest rule that fired and whose quest is
    /// still ready holds first place, so nothing below it fires.
    #[must_use]
    pub fn find_winner(&self, now: i64, current_meta: &str) -> Option<usize> {
        for (i, r) in self.config.rules.iter().enumerate() {
            if !r.s.enabled || (r.s.fired && !r.s.repeat) || !r.error.is_empty() {
                continue;
            }
            if r.s.trigger == Trigger::QuestReady && r.latched {
                if self.quest_state(&r.s.quest, now).0 == QuestState::Ready {
                    return None;
                }
                continue;
            }
            if !meta_matches(&r.s.only_on_meta, current_meta) {
                continue;
            }
            if self.is_due(r, now) {
                return Some(i);
            }
        }
        None
    }

    #[must_use]
    pub fn is_due(&self, r: &Rule, now: i64) -> bool {
        if r.s.meta.is_empty() {
            return false;
        }
        match r.s.trigger {
            Trigger::QuestReady => self.quest_state(&r.s.quest, now).0 == QuestState::Ready,
            Trigger::AfterMinutesOnMeta => self
                .meta_since_ms
                .is_some_and(|t| as_minutes(now - t) >= r.s.minutes),
            Trigger::EveryMinutes => r
                .every_anchor_ms
                .is_some_and(|t| as_minutes(now - t) >= r.s.minutes),
            Trigger::Countdown => {
                r.s.countdown_ends_unix_ms != 0 && now >= r.s.countdown_ends_unix_ms
            }
        }
    }

    fn mark_fired(&mut self, index: usize, now: i64, reason: &str) {
        self.last_switch_ms = Some(now);
        // Loading the same meta again counts as a new load.
        self.meta_since_ms = Some(now);
        self.pending_rule = None;
        self.wait_reason.clear();
        let r = &mut self.config.rules[index];
        r.fire_count += 1;
        r.last_fired_ms = Some(now);
        if !r.s.repeat {
            r.s.fired = true;
        }
        match r.s.trigger {
            Trigger::QuestReady => r.latched = r.s.repeat,
            Trigger::EveryMinutes => r.every_anchor_ms = Some(now),
            Trigger::Countdown => {
                r.s.countdown_ends_unix_ms = if r.s.repeat {
                    now.saturating_add(minutes_ms(r.s.minutes))
                } else {
                    0
                };
            }
            Trigger::AfterMinutesOnMeta => {}
        }
        self.last_switch_text = format!("{} ({reason})", r.s.meta);
        self.dirty = true;
    }

    // ── What the panel and the status show ─────────────────────────────────────────────────

    /// When the rule is due.
    #[must_use]
    pub fn due_at(&self, r: &Rule, now: i64) -> Due {
        match r.s.trigger {
            Trigger::QuestReady => match self.quest_state(&r.s.quest, now) {
                (QuestState::Unknown, _) => Due::Unknown,
                (QuestState::Never, _) => Due::Never,
                // Never done means ready since always, at a fixed time so the view doesn't change.
                (QuestState::Ready, None) => Due::At(NEVER_DONE_READY_AT),
                (_, at) => at.map_or(Due::Unknown, Due::At),
            },
            Trigger::AfterMinutesOnMeta => self.meta_since_ms.map_or(Due::Unknown, |t| {
                Due::At(t.saturating_add(minutes_ms(r.s.minutes)))
            }),
            Trigger::EveryMinutes => r.every_anchor_ms.map_or(Due::Unknown, |t| {
                Due::At(t.saturating_add(minutes_ms(r.s.minutes)))
            }),
            Trigger::Countdown => {
                if r.s.countdown_ends_unix_ms == 0 {
                    Due::Unknown
                } else {
                    Due::At(r.s.countdown_ends_unix_ms)
                }
            }
        }
    }

    /// The rule's state in a few of RynthAi's words, or nothing when its due time says it all.
    #[must_use]
    pub fn rule_state(&self, index: usize, now: i64) -> String {
        let r = &self.config.rules[index];
        if !r.s.enabled {
            return "off".into();
        }
        if !r.error.is_empty() {
            return format!("error: {}", r.error);
        }
        if r.s.fired && !r.s.repeat {
            return "fired (one-shot)".into();
        }
        if r.s.meta.is_empty() {
            return "no meta picked".into();
        }
        if self.pending_rule == Some(index) && !self.wait_reason.is_empty() {
            return format!("waiting: {}", self.wait_reason);
        }
        if self.pending_rule == Some(index) {
            return "switching".into();
        }
        if r.s.trigger == Trigger::QuestReady {
            if r.s.quest.is_empty() {
                return "no quest named".into();
            }
            let (qs, _) = self.quest_state(&r.s.quest, now);
            if r.latched && qs == QuestState::Ready {
                return "fired, holding while the quest is ready".into();
            }
            if qs == QuestState::Unknown {
                return if self.server_disabled {
                    "/myquests is off on this server".into()
                } else {
                    "no /myquests yet".into()
                };
            }
            if qs == QuestState::Never {
                return "never (solve limit reached)".into();
            }
        }
        if r.s.trigger == Trigger::Countdown && r.s.countdown_ends_unix_ms == 0 {
            return "not started".into();
        }
        String::new()
    }

    /// The lines `/ra metamgr status` says, in plain sentences.
    #[must_use]
    pub fn status_lines(&self, now: i64, current_meta: &str) -> Vec<String> {
        let c = &self.config;
        let mut lines = Vec::new();
        let rules = match c.rules.len() {
            1 => "1 rule".to_owned(),
            n => format!("{n} rules"),
        };
        lines.push(format!(
            "The Meta Manager is {} with {rules}.",
            if c.enabled { "on" } else { "off" }
        ));
        lines.push(if !self.has_quest_rules() {
            "It has no quest rules, so it does not poll /myquests.".to_owned()
        } else if self.server_disabled {
            "The server has /myquests turned off.".to_owned()
        } else {
            match self.last_poll_ms {
                None => format!("It polls /myquests every {} min.", c.poll_minutes),
                Some(at) => format!(
                    "It polls /myquests every {} min. The last poll was {} ago and read {} quests.",
                    c.poll_minutes,
                    ago(now - at),
                    self.quests.len()
                ),
            }
        });
        lines.push(format!(
            "A switch waits up to {} s for a safe moment, at least {} s after the last one{}.",
            c.max_wait_seconds,
            c.min_gap_seconds,
            if c.allow_while_stopped {
                ", and also while the macro is stopped"
            } else {
                ""
            }
        ));
        let win = if c.enabled {
            self.find_winner(now, current_meta)
        } else {
            None
        };
        for (i, r) in c.rules.iter().enumerate() {
            let mut when = self.rule_state(i, now);
            if when.is_empty() {
                when = match self.due_at(r, now) {
                    Due::Unknown => "?".to_owned(),
                    Due::Never => "never".to_owned(),
                    Due::At(at) if at <= now => "ready".to_owned(),
                    Due::At(at) => format!("in {}", ago(at - now)),
                };
            }
            let only = if r.s.only_on_meta.is_empty() {
                String::new()
            } else {
                format!(" while {} is loaded", r.s.only_on_meta)
            };
            let fired = if r.fire_count > 0 {
                format!(" It fired {} times.", r.fire_count)
            } else {
                String::new()
            };
            let first = if win == Some(i) {
                " It is the first match."
            } else {
                ""
            };
            lines.push(format!(
                "Rule {} loads {} when {}{only}, {}. Now {when}.{fired}{first}",
                i + 1,
                if r.s.meta.is_empty() { "?" } else { &r.s.meta },
                trigger_text(&r.s),
                if r.s.repeat { "each time" } else { "once" },
            ));
        }
        if !self.last_switch_text.is_empty() {
            lines.push(format!("The last switch was {}.", self.last_switch_text));
        }
        lines
    }

    /// What the panel shows, RynthAi's snapshot of the schedule.
    #[must_use]
    pub fn view(&self, now: i64, current_meta: &str) -> ScheduleView {
        let c = &self.config;
        let first_match = if c.enabled {
            self.pending_rule
                .or_else(|| self.find_winner(now, current_meta))
        } else {
            None
        };
        ScheduleView {
            now_ms: now,
            enabled: c.enabled,
            poll_minutes: c.poll_minutes,
            max_wait_seconds: c.max_wait_seconds,
            min_gap_seconds: c.min_gap_seconds,
            allow_while_stopped: c.allow_while_stopped,
            polling: c.enabled && self.has_quest_rules() && !self.server_disabled,
            server_disabled: self.server_disabled,
            have_quest_list: self.have_full_list,
            quest_count: self.quests.len(),
            last_poll_ms: self.last_poll_ms,
            last_switch: self.last_switch_text.clone(),
            last_switch_ms: self.last_switch_ms,
            first_match,
            rules: c
                .rules
                .iter()
                .enumerate()
                .map(|(i, r)| ScheduleRuleView {
                    settings: r.s.clone(),
                    fire_count: r.fire_count,
                    last_fired_ms: r.last_fired_ms,
                    due: self.due_at(r, now),
                    state: self.rule_state(i, now),
                })
                .collect(),
        }
    }
}

/// The schedule as the panel shows it, RynthAi's `schedule` snapshot. Times are Unix
/// milliseconds on the same clock as `now_ms`, so the panel counts down between views.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleView {
    /// When the view was built.
    pub now_ms: i64,
    pub enabled: bool,
    pub poll_minutes: i32,
    pub max_wait_seconds: i32,
    pub min_gap_seconds: i32,
    pub allow_while_stopped: bool,
    /// The manager polls `/myquests`, being on with a quest rule where the server allows it.
    pub polling: bool,
    pub server_disabled: bool,
    pub have_quest_list: bool,
    pub quest_count: usize,
    pub last_poll_ms: Option<i64>,
    /// The last switch in RynthAi's words, empty for none.
    pub last_switch: String,
    pub last_switch_ms: Option<i64>,
    /// The rule that fires next, while the manager is on.
    pub first_match: Option<usize>,
    pub rules: Vec<ScheduleRuleView>,
}

/// One rule as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleRuleView {
    pub settings: RuleSettings,
    /// How often it fired this session.
    pub fire_count: u32,
    pub last_fired_ms: Option<i64>,
    pub due: Due,
    /// Its state in RynthAi's words ("waiting: combat"), or empty when the due time says it all.
    pub state: String,
}
