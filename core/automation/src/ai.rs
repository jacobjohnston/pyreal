//! The AI bridge: a feature hands it the lines its keywords can't place, it asks Claude through
//! the Messages API on the owner's own key, and it carries out the answer's tool calls, each
//! checked again.
//!
//! The bridge holds no key and makes no connection. It builds each request's body
//! ([`wire::body`]) and hands it out as an [`Outgoing`] that the run controller gates by the
//! feature's own key (`buff_bot_ai`, `shop_ai`) and the client's transport sends; the answer
//! comes back as a [`Delivery`]. What a feature offers is a [`Helper`]: its instructions and the
//! owner's setup (the cached prefix), its own tools, the facts about the player that the player
//! can't fake, its polite fixed reply, and how it tells. Every feature gets `reply` and `decline`
//! from the bridge; Buff Others adds `queue_buffs` and `status`, and the Shop adds `find_stock`.
//!
//! Each player's conversation is sent append-only: the player's words as one line of data, the
//! facts that changed since they were last sent as a `system` turn, and the answer verbatim, so
//! all but the newest exchange is read from the cache. Past [`KEEP_EXCHANGES`] the oldest
//! [`DROP_EXCHANGES`] go, the thinking left is taken out and the facts are sent in full again.
//!
//! The owner's limits ([`AiSettings`]) and fair shares decide who is asked: a day's spend, a
//! quarter of it for any one player, answers per player an hour, one request every two seconds,
//! one question per player out at a time and none for lines a few seconds apart. A 429 or 529
//! pauses every request. Whatever goes wrong (no key, a refused key, an error, a refusal, a
//! limit) is said back to the feature as [`Hear::Keywords`] or through [`Helper::fixed_reply`], and
//! the feature answers with its keywords. The first line to each player in a session is the
//! feature's fixed disclosure ([`Helper::disclosure`], Buff Others' is [`DISCLOSURE`]), once their
//! words have gone to Anthropic.

pub mod clean;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
pub mod meter;
pub mod wire;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;
use serde_json::{Map, Value};

use crate::clock::Clock;
pub use meter::{money, Day, Model, Spend, Usage, CENT, DOLLAR};
pub use wire::{Answer, Call, Failure};

/// What Buff Others tells every player in the first reply after their words go to Claude. The
/// owner can't change it or turn it off.
pub const DISCLOSURE: &str =
    "I am automated and cast buffs on request. I use AI to answer, and your message is sent to Anthropic.";

/// Exchanges kept with one player, and how many of the oldest go past that.
pub const KEEP_EXCHANGES: usize = 12;
pub const DROP_EXCHANGES: usize = 6;
/// A conversation quiet this long is forgotten.
pub const FORGET_AFTER: Duration = Duration::from_secs(20 * 60);
/// How long every request waits after the API says it is busy without saying how long.
pub const BUSY_PAUSE: Duration = Duration::from_secs(20);
/// How long requests wait after the account's own spend limit is reached.
pub const SPEND_LIMIT_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Requests one line may make before it is answered (a `status` call asks again).
pub const MOST_ROUNDS: u32 = 3;
/// Tool calls carried out from one answer.
pub const MOST_CALLS: usize = 4;
/// Failures in a row that the owner's log is told of.
pub const FAILING: u32 = 5;
/// Seconds between the lines of one reply.
pub const LINE_GAP: Duration = Duration::from_millis(1500);
/// A request with no answer this long is given up (the client's own wait is shorter).
pub const REQUEST_WAIT: Duration = Duration::from_secs(90);

/// A request for the client to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// The feature whose gate it passes (`buff_bot_ai`).
    pub feature: BotFeature,
    pub id: u64,
    /// The Messages API body, without the key.
    pub body: String,
}

/// The HTTP answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    /// The `retry-after` header, as sent.
    pub retry_after: Option<String>,
    pub body: String,
}

/// A request's answer, or why it never reached the API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub feature: BotFeature,
    pub id: u64,
    pub reply: Result<HttpReply, String>,
}

/// What the client knows of the owner's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyState {
    /// None is kept.
    #[default]
    Missing,
    /// One is kept in the keychain.
    Kept,
    /// The API refused the one kept.
    Refused,
}

/// The owner's limits and choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiSettings {
    pub model: Model,
    /// The most spent a day, in billionths of a dollar.
    pub daily_limit: u64,
    /// AI answers one player may have in an hour.
    pub per_player_hour: u32,
    /// The least time between two requests.
    pub gap: Duration,
    /// A player's lines closer together than this go unanswered.
    pub too_fast: Duration,
    /// Links in replies are told.
    pub links: bool,
    /// Words the owner bans: a reply holding one is not told.
    pub banned: Vec<String>,
    /// Questions waiting for their turn at most.
    pub most_waiting: usize,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            model: Model::Haiku,
            daily_limit: DOLLAR,
            per_player_hour: 10,
            gap: Duration::from_secs(2),
            too_fast: Duration::from_secs(4),
            links: false,
            banned: Vec::new(),
            most_waiting: 8,
        }
    }
}

/// The player who spoke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speaker {
    pub name: String,
    pub id: Option<u32>,
}

impl Speaker {
    fn key(&self) -> String {
        self.name.trim().trim_start_matches('+').to_lowercase()
    }
}

/// A text parameter of a tool and the longest value taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub description: &'static str,
    pub longest: usize,
}

/// One of a feature's own tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperTool {
    pub name: &'static str,
    pub description: &'static str,
    pub params: &'static [Param],
    /// Carried out, it answers the player: no further request is made for the line.
    pub ends: bool,
}

/// What a tool did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The tool's result as the model reads it.
    pub result: String,
    pub ok: bool,
    /// It told the player something.
    pub told: bool,
}

impl Done {
    #[must_use]
    pub fn ok(result: impl Into<String>, told: bool) -> Self {
        Self {
            result: result.into(),
            ok: true,
            told,
        }
    }

    #[must_use]
    pub fn no(result: impl Into<String>) -> Self {
        Self {
            result: result.into(),
            ok: false,
            told: false,
        }
    }
}

/// How a line a player said was answered, for the conversation the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Claude answered.
    Ai,
    /// Claude declined; the player had the fixed reply.
    Declined,
    /// Claude could not answer; the player had the fixed reply.
    Fallback,
}

/// What a feature offers the bridge.
pub trait Helper {
    /// The instructions and the owner's setup: the cached prefix, the same bytes every request.
    fn system(&self) -> String;
    /// Its own tools; the bridge adds `reply` and `decline`.
    fn tools(&self) -> Vec<HelperTool>;
    /// Facts about `who` the player can't fake, as `key` and value, rounded so small changes are
    /// the same text.
    fn facts(&self, who: &Speaker) -> Vec<(String, String)>;
    /// One of its own tools for `who`, its input already checked against the tool.
    fn carry_out(&mut self, who: &Speaker, name: &str, input: &Map<String, Value>) -> Done;
    /// The polite fixed line a decline or a failure answers with.
    fn fixed_reply(&self) -> String;
    /// Lines one reply may run to.
    fn most_lines(&self) -> usize;
    /// Tell `who` `line`, `after` from now.
    fn say(&mut self, who: &Speaker, line: String, after: Duration);
    /// How `who`'s line was answered, a line for the owner's log, and what Claude did that its
    /// told lines don't show (what it queued, why it declined or didn't answer).
    fn answered(&mut self, who: &Speaker, how: How, log: String, detail: String);
    /// The fixed line saying the answers are automated and the player's words go to Anthropic,
    /// told once to each player whose words were sent. Never the owner's to change.
    fn disclosure(&self) -> &'static str;
}

/// What keeps a feature's spend: the client hands it the total every Pyreal on the computer spent
/// today, so the owner's daily limit holds across characters and features.
pub trait SpendKeeper {
    fn spend(&self) -> Spend;
    fn restore_spend(&self, sp: Spend);
}

/// What became of a line given to the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hear {
    /// It will be asked; nothing is said yet.
    Asked,
    /// It goes unanswered: the player's question is out, or they talk too fast.
    Quiet,
    /// Claude won't be asked, and why: the feature answers with its keywords.
    Keywords(String),
}

/// One player's conversation.
#[derive(Debug, Clone, Default)]
struct Talk {
    who: Option<Speaker>,
    /// As sent, oldest first; appended to and never edited, until the oldest are dropped.
    messages: Vec<Value>,
    /// Where each exchange's first message is.
    starts: Vec<usize>,
    /// Results owed to the last answer's calls, sent with the next user turn.
    owed: Vec<Value>,
    /// Each fact's value as last sent.
    facts: BTreeMap<String, String>,
    /// When the player last said something.
    last: Duration,
    /// The line waiting to be asked, and the request out.
    waiting: Option<String>,
    in_flight: Option<u64>,
    /// Requests made for the line in hand.
    rounds: u32,
    /// What the line in hand was, for the log.
    line: String,
    /// Messages, owed results and facts before the request out, put back if it fails.
    undo: Option<Undo>,
}

/// A conversation before a request went out: its length, the results owed, the facts sent and
/// the exchanges begun.
#[derive(Debug, Clone, Default)]
struct Undo {
    len: usize,
    owed: Vec<Value>,
    facts: BTreeMap<String, String>,
    starts: usize,
}

/// What the window shows of the AI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiDesk {
    pub model: String,
    pub replies_today: u32,
    pub today: String,
    pub month: String,
    pub limit: String,
    /// Why it answers with keywords now, when it does.
    pub keywords_why: Option<String>,
    pub key: KeyState,
    /// The share of today's prompt tokens read from the cache, in percent.
    pub cached_percent: u64,
    /// Requests out or waiting.
    pub busy: usize,
}

/// The bridge for one feature.
pub struct Bridge {
    feature: BotFeature,
    settings: AiSettings,
    clock: Arc<dyn Clock>,
    key: KeyState,
    talks: BTreeMap<String, Talk>,
    /// Players whose words have gone to Anthropic and who were told so, this session.
    disclosed: BTreeSet<String>,
    /// Players waiting for their turn, oldest first.
    queue: VecDeque<String>,
    /// Which player each request out is for, and when it went.
    out: BTreeMap<u64, (String, Duration)>,
    next_id: u64,
    /// No request before then.
    next_send: Duration,
    paused_until: Option<Duration>,
    /// Why it is paused.
    pause_why: String,
    spend: Spend,
    /// Today's spend per player.
    spent_by: BTreeMap<String, u64>,
    /// Each player's AI answers in the last hour.
    answers: BTreeMap<String, VecDeque<Duration>>,
    failing: u32,
    /// Owner's log lines already written today, by kind.
    logged: BTreeSet<(&'static str, Day)>,
    /// The last reason it answered with keywords, for the window.
    last_why: Option<String>,
    /// Lines for the owner's log not yet taken.
    pending_notes: Vec<String>,
    /// The day `spent_by` counts.
    spent_day: Day,
    /// The engine's time at the last call that had it.
    now: Duration,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge")
            .field("feature", &self.feature)
            .field("settings", &self.settings)
            .field("key", &self.key)
            .field("talks", &self.talks.len())
            .finish_non_exhaustive()
    }
}

/// The bridge's own tools.
const REPLY: HelperTool = HelperTool {
    name: "reply",
    description: "Tell the player who spoke a short answer in plain words. It goes to them alone, \
                  as a tell, split into at most a few short chat lines.",
    params: &[Param {
        name: "text",
        description: "What to tell them: one or two short sentences, no commands, no links.",
        longest: 600,
    }],
    ends: true,
};

const DECLINE: HelperTool = HelperTool {
    name: "decline",
    description: "Say no to a request no tool can do, or to words that are not a request for \
                  this service. The player is told a fixed polite line; your reason goes only to \
                  the owner's log.",
    params: &[Param {
        name: "reason",
        description: "Why, in a few words, for the owner.",
        longest: 300,
    }],
    ends: true,
};

impl Bridge {
    #[must_use]
    pub fn new(feature: BotFeature, settings: AiSettings, clock: Arc<dyn Clock>) -> Self {
        let today = Day::of(clock.wall());
        Self {
            feature,
            settings,
            clock,
            key: KeyState::Missing,
            talks: BTreeMap::new(),
            disclosed: BTreeSet::new(),
            queue: VecDeque::new(),
            out: BTreeMap::new(),
            next_id: 0,
            next_send: Duration::ZERO,
            paused_until: None,
            pause_why: String::new(),
            spend: Spend {
                day: today,
                ..Spend::default()
            },
            spent_by: BTreeMap::new(),
            answers: BTreeMap::new(),
            failing: 0,
            logged: BTreeSet::new(),
            last_why: None,
            pending_notes: Vec::new(),
            spent_day: today,
            now: Duration::ZERO,
        }
    }

    #[must_use]
    pub const fn feature(&self) -> BotFeature {
        self.feature
    }

    #[must_use]
    pub const fn settings(&self) -> &AiSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, s: AiSettings) {
        self.settings = s;
    }

    #[must_use]
    pub const fn key(&self) -> KeyState {
        self.key
    }

    pub fn set_key(&mut self, k: KeyState) {
        if k != self.key {
            self.key = k;
            if k == KeyState::Kept {
                self.failing = 0;
            }
        }
    }

    /// Today's and this month's spend, rolled to today.
    #[must_use]
    pub fn spend(&self) -> Spend {
        let mut s = self.spend;
        s.roll(self.day());
        s
    }

    /// The spend kept from before, or every client's on this key.
    pub fn restore(&mut self, s: Spend) {
        // The tokens are this client's own count, for the cache's share; the file keeps money.
        let usage = self.spend.usage;
        let day = self.spend.day;
        self.spend = s;
        self.spend.roll(self.day());
        if self.spend.day == day {
            self.spend.usage = usage;
        }
    }

    fn day(&self) -> Day {
        Day::of(self.clock.wall())
    }

    /// Each player's share of the day starts again on a new day.
    fn roll_shares(&mut self, day: Day) {
        if day != self.spent_day {
            self.spent_by.clear();
            self.spent_day = day;
        }
    }

    /// The conversation as it will be sent, for tests.
    #[must_use]
    pub fn conversation(&self, name: &str) -> Option<&[Value]> {
        self.talks
            .get(&name.trim().to_lowercase())
            .map(|t| t.messages.as_slice())
    }

    /// Whether `name` was told the disclosure this session.
    #[must_use]
    pub fn disclosed(&self, name: &str) -> bool {
        self.disclosed.contains(&name.trim().to_lowercase())
    }

    /// Every tool the model is offered: the feature's own, then `reply` and `decline`.
    fn all_tools(helper: &dyn Helper) -> Vec<HelperTool> {
        let mut t = helper.tools();
        t.retain(|x| x.name != REPLY.name && x.name != DECLINE.name);
        t.push(REPLY);
        t.push(DECLINE);
        t
    }

    fn definitions(tools: &[HelperTool]) -> Vec<Value> {
        tools
            .iter()
            .map(|t| {
                let params: Vec<(&str, &str)> =
                    t.params.iter().map(|p| (p.name, p.description)).collect();
                wire::tool_definition(t.name, t.description, &params)
            })
            .collect()
    }

    /// Why Claude can't be asked at all now, if it can't.
    fn closed(&mut self, now: Duration) -> Option<String> {
        match self.key {
            KeyState::Missing => {
                return Some("No Claude key is connected, so it answers with keywords.".into())
            }
            KeyState::Refused => {
                return Some(
                    "Anthropic refused the Claude key, so it answers with keywords.".into(),
                )
            }
            KeyState::Kept => {}
        }
        let day = self.day();
        self.spend.roll(day);
        self.roll_shares(day);
        if self.spend.today >= self.settings.daily_limit {
            let why = format!(
                "Today's limit of {} is spent, so it answers with keywords until tomorrow.",
                money(self.settings.daily_limit)
            );
            self.log_once("limit", &why);
            return Some(why);
        }
        if let Some(until) = self.paused_until {
            if now < until {
                return Some(self.pause_why.clone());
            }
            self.paused_until = None;
        }
        None
    }

    fn log_once(&mut self, kind: &'static str, line: &str) -> bool {
        let day = self.day();
        self.logged.insert((kind, day)) && {
            self.pending_notes.push(line.to_owned());
            true
        }
    }

    /// A line `who` said that the keywords could not place.
    pub fn hear(&mut self, who: &Speaker, text: &str, now: Duration) -> Hear {
        let words = clean::heard(text);
        if words.is_empty() {
            return Hear::Keywords("The line was empty.".into());
        }
        if let Some(why) = self.closed(now) {
            self.last_why = Some(why.clone());
            return Hear::Keywords(why);
        }
        let k = who.key();
        self.forget_quiet(now);
        let talk = self.talks.entry(k.clone()).or_default();
        let fast = talk.last != Duration::ZERO
            && now.saturating_sub(talk.last) < self.settings.too_fast
            && talk.who.is_some();
        let busy = talk.waiting.is_some() || talk.in_flight.is_some();
        talk.who = Some(who.clone());
        if busy || fast {
            talk.last = now;
            return Hear::Quiet;
        }
        let hour = self.answers.entry(k.clone()).or_default();
        while hour
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= Duration::from_secs(3600))
        {
            hour.pop_front();
        }
        let per_hour = usize::try_from(self.settings.per_player_hour).unwrap_or(usize::MAX);
        if hour.len() >= per_hour {
            let why = format!(
                "{} has had {} AI answers this hour, so they get keyword answers for now.",
                who.name, self.settings.per_player_hour
            );
            self.last_why = Some(why.clone());
            return Hear::Keywords(why);
        }
        if self.spent_by.get(&k).copied().unwrap_or(0) >= self.settings.daily_limit / 4 {
            let why = format!(
                "{} has had a quarter of today's limit, so they get keyword answers until tomorrow.",
                who.name
            );
            self.last_why = Some(why.clone());
            return Hear::Keywords(why);
        }
        if self.queue.len() >= self.settings.most_waiting {
            let why =
                "Too many questions are waiting, so this one has a keyword answer.".to_owned();
            self.last_why = Some(why.clone());
            return Hear::Keywords(why);
        }
        let talk = self.talks.entry(k.clone()).or_default();
        talk.last = now;
        talk.waiting = Some(words.clone());
        talk.line = words;
        talk.rounds = 0;
        self.queue.push_back(k);
        self.last_why = None;
        Hear::Asked
    }

    fn forget_quiet(&mut self, now: Duration) {
        self.talks.retain(|_, t| {
            t.waiting.is_some()
                || t.in_flight.is_some()
                || now.saturating_sub(t.last) < FORGET_AFTER
        });
    }

    /// The requests due now: at most one, no sooner than the gap after the last, none while
    /// paused.
    pub fn requests(&mut self, helper: &mut dyn Helper, now: Duration) -> Vec<Outgoing> {
        self.now = now;
        // A request never answered is given up, so its player is not left waiting.
        let stale: Vec<u64> = self
            .out
            .iter()
            .filter(|(_, (_, at))| now.saturating_sub(*at) >= REQUEST_WAIT)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            if let Some((k, _)) = self.out.remove(&id) {
                self.undo(&k);
                self.failing += 1;
                self.give_up(&k, "Claude took too long to answer.", helper);
            }
        }
        if self.queue.is_empty() || now < self.next_send {
            return Vec::new();
        }
        if let Some(why) = self.closed(now) {
            // Everyone waiting has the fixed reply.
            while let Some(k) = self.queue.pop_front() {
                self.give_up(&k, &why, helper);
            }
            return Vec::new();
        }
        let Some(k) = self.queue.pop_front() else {
            return Vec::new();
        };
        let Some(out) = self.build(&k, helper) else {
            return Vec::new();
        };
        self.next_send = now + self.settings.gap;
        vec![out]
    }

    /// The request for `k`'s line in hand.
    fn build(&mut self, k: &str, helper: &dyn Helper) -> Option<Outgoing> {
        let tools = Self::all_tools(helper);
        let defs = Self::definitions(&tools);
        let system = helper.system();
        let talk = self.talks.get_mut(k)?;
        let who = talk.who.clone()?;
        let said = talk.waiting.take();
        // A new line past the kept exchanges: the oldest go and the facts are sent in full.
        if said.is_some() && talk.starts.len() >= KEEP_EXCHANGES {
            trim(talk);
        }
        talk.undo = Some(Undo {
            len: talk.messages.len(),
            owed: talk.owed.clone(),
            facts: talk.facts.clone(),
            starts: talk.starts.len(),
        });
        if said.is_some() {
            talk.starts.push(talk.messages.len());
        }
        let results = std::mem::take(&mut talk.owed);
        talk.messages
            .push(wire::user_turn(results, said.as_deref()));
        let mut changed = Vec::new();
        for (key, value) in helper.facts(&who) {
            if talk.facts.get(&key) != Some(&value) {
                changed.push(format!("{key}: {value}"));
                talk.facts.insert(key, value);
            }
        }
        if !changed.is_empty() {
            talk.messages.push(wire::facts_turn(&changed.join("\n")));
        }
        self.next_id += 1;
        let id = self.next_id;
        talk.in_flight = Some(id);
        talk.rounds += 1;
        self.out.insert(id, (k.to_owned(), self.now));
        Some(Outgoing {
            feature: self.feature,
            id,
            body: wire::body(self.settings.model, &defs, &system, &talk.messages),
        })
    }

    /// The world could not send request `id`.
    pub fn refused(&mut self, id: u64, why: &str, helper: &mut dyn Helper) {
        if let Some((k, _)) = self.out.remove(&id) {
            self.undo(&k);
            // Not sent: their words did not go to Anthropic in this request.
            if let Some(t) = self.talks.get_mut(&k) {
                t.rounds = t.rounds.saturating_sub(1);
            }
            self.give_up(&k, why, helper);
        }
    }

    /// The feature was turned off or refused: every question out or waiting has the fixed reply.
    pub fn abandon(&mut self, helper: &mut dyn Helper) {
        let why = "AI answers were turned off.";
        let ids: Vec<u64> = self.out.keys().copied().collect();
        for id in ids {
            if let Some((k, _)) = self.out.remove(&id) {
                self.undo(&k);
                self.give_up(&k, why, helper);
            }
        }
        while let Some(k) = self.queue.pop_front() {
            self.give_up(&k, why, helper);
        }
    }

    fn undo(&mut self, k: &str) {
        if let Some(t) = self.talks.get_mut(k) {
            t.in_flight = None;
            if let Some(u) = t.undo.take() {
                t.messages.truncate(u.len);
                t.owed = u.owed;
                t.facts = u.facts;
                t.starts.truncate(u.starts);
            }
        }
    }

    /// `k`'s line is not answered by Claude: the fixed reply, told after the disclosure when their
    /// words went to Anthropic.
    fn give_up(&mut self, k: &str, why: &str, helper: &mut dyn Helper) {
        let Some(t) = self.talks.get_mut(k) else {
            return;
        };
        t.waiting = None;
        t.in_flight = None;
        let line = std::mem::take(&mut t.line);
        let sent = t.rounds > 0;
        t.rounds = 0;
        let Some(who) = t.who.clone() else {
            return;
        };
        let mut after = Duration::ZERO;
        if sent {
            after = self.disclose(&who, helper);
        }
        helper.say(&who, helper.fixed_reply(), after);
        self.last_why = Some(why.to_owned());
        helper.answered(
            &who,
            How::Fallback,
            format!("{} said \"{line}\". Claude did not answer: {why}", who.name),
            format!("Claude did not answer: {}", why.trim_end_matches('.')),
        );
    }

    /// The disclosure to `who` if not yet told; when the next line may go.
    fn disclose(&mut self, who: &Speaker, helper: &mut dyn Helper) -> Duration {
        if self.disclosed.insert(who.key()) {
            helper.say(who, helper.disclosure().to_owned(), Duration::ZERO);
            return LINE_GAP;
        }
        Duration::ZERO
    }

    /// The answer to a request.
    pub fn delivered(&mut self, d: &Delivery, helper: &mut dyn Helper, now: Duration) {
        if d.feature != self.feature {
            return;
        }
        let Some((k, _)) = self.out.remove(&d.id) else {
            return;
        };
        let answer = match &d.reply {
            Ok(r) => wire::read(r.status, r.retry_after.as_deref(), &r.body),
            Err(e) => Answer::Failed(Failure::unreached(e)),
        };
        let day = self.day();
        let usage = match &answer {
            Answer::Said { usage, .. } | Answer::Refused { usage } | Answer::TooLong { usage } => {
                Some(*usage)
            }
            Answer::Failed(_) => None,
        };
        if let Some(u) = usage {
            let cost = u.cost(self.settings.model);
            self.spend.add(day, cost, &u);
            self.roll_shares(day);
            *self.spent_by.entry(k.clone()).or_insert(0) += cost;
        }
        match answer {
            Answer::Said {
                content,
                calls,
                tool_use,
                ..
            } => {
                self.failing = 0;
                self.answer(&k, content, &calls, tool_use, helper, now);
            }
            Answer::Refused { .. } => {
                self.undo(&k);
                self.give_up(&k, "Claude declined to answer that line.", helper);
            }
            Answer::TooLong { .. } => {
                self.undo(&k);
                self.give_up(&k, "Claude's answer ran too long.", helper);
            }
            Answer::Failed(f) => {
                self.undo(&k);
                self.failed(&f, now);
                let why = self.failure_words(&f);
                self.give_up(&k, &why, helper);
            }
        }
    }

    fn failure_words(&self, f: &Failure) -> String {
        if f.key_refused() {
            "Anthropic refused the Claude key, so it answers with keywords.".into()
        } else if f.spend_limit {
            "Your Claude Console spend limit is reached, so it answers with keywords.".into()
        } else if f.busy() {
            self.pause_why.clone()
        } else if f.status == 0 {
            format!("Claude could not be reached: {}.", f.why)
        } else {
            format!("Claude could not answer ({}).", f.status)
        }
    }

    fn failed(&mut self, f: &Failure, now: Duration) {
        self.failing += 1;
        if f.key_refused() {
            self.key = KeyState::Refused;
            self.log_once(
                "key",
                &format!(
                    "Anthropic refused the Claude key. {} answers with keywords until a key that works is connected.",
                    self.feature.needs().unwrap_or(self.feature).name()
                ),
            );
        } else if f.spend_limit {
            self.paused_until = Some(now + SPEND_LIMIT_PAUSE);
            self.pause_why =
                "Your Claude Console spend limit is reached, so it answers with keywords.".into();
            self.log_once(
                "console",
                "The Claude Console's spend limit for this key is reached.",
            );
        } else if f.busy() {
            let wait = f
                .retry_after
                .map_or(BUSY_PAUSE, Duration::from_secs)
                .max(Duration::from_secs(1));
            let until = now + wait;
            self.paused_until = Some(self.paused_until.map_or(until, |u| u.max(until)));
            self.pause_why = "Claude is busy, so it answers with keywords for a moment.".into();
        }
        if self.failing >= FAILING {
            let line = format!(
                "Claude failed {} times in a row. The last: {}",
                self.failing, f.why
            );
            self.log_once("failing", &line);
        }
    }

    /// Lines for the owner's log since they were last taken.
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_notes)
    }

    /// An answer for `k`: its tool calls carried out in order, each checked again.
    fn answer(
        &mut self,
        k: &str,
        content: Value,
        calls: &[Call],
        tool_use: bool,
        helper: &mut dyn Helper,
        now: Duration,
    ) {
        let tools = Self::all_tools(helper);
        let most = helper.most_lines().max(1);
        let (links, banned) = (self.settings.links, self.settings.banned.clone());
        let Some(t) = self.talks.get_mut(k) else {
            return;
        };
        t.in_flight = None;
        t.undo = None;
        t.messages
            .push(serde_json::json!({"role": "assistant", "content": content}));
        let Some(who) = t.who.clone() else {
            return;
        };
        let line = t.line.clone();
        // Their words have gone to Anthropic: told so first.
        let mut after = self.disclose(&who, helper);
        let mut results = Vec::new();
        let mut used: BTreeSet<String> = BTreeSet::new();
        let (mut ended, mut told, mut declined) = (false, false, None);
        let mut did: Vec<String> = Vec::new();
        for (i, call) in calls.iter().enumerate() {
            let checked = if i >= MOST_CALLS {
                Err("Too many tool calls in one answer; this one was not carried out.".to_owned())
            } else if !used.insert(call.name.clone()) {
                Err("Each tool may be called once in an answer.".to_owned())
            } else {
                check(call, &tools)
            };
            let input = match checked {
                Ok(i) => i,
                Err(why) => {
                    did.push(format!("{} refused ({why})", call.name));
                    results.push(wire::tool_result(&call.id, &why, true));
                    continue;
                }
            };
            let done = match call.name.as_str() {
                "reply" => {
                    let text = input
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let lines = clean::tell_lines(text, most, links, &banned);
                    if lines.is_empty() {
                        did.push("reply dropped".into());
                        Done::no(
                            "The reply was not told: it was empty or held a word the owner bans.",
                        )
                    } else {
                        for l in &lines {
                            helper.say(&who, l.clone(), after);
                            after += LINE_GAP;
                        }
                        did.push(format!("replied \"{}\"", lines.join(" ")));
                        Done::ok("Told.", true)
                    }
                }
                "decline" => {
                    let reason = input
                        .get("reason")
                        .and_then(Value::as_str)
                        .map(clean::heard)
                        .unwrap_or_default();
                    declined = Some(reason.clone());
                    did.push(format!("declined ({reason})"));
                    helper.say(&who, helper.fixed_reply(), after);
                    after += LINE_GAP;
                    Done::ok("Declined; the player was told the fixed line.", true)
                }
                name => {
                    let d = helper.carry_out(&who, name, &input);
                    did.push(format!(
                        "{}{}{}",
                        tool_words(name),
                        input_words(&input),
                        if d.ok { "" } else { ", which was refused" }
                    ));
                    d
                }
            };
            let ends = tools
                .iter()
                .find(|x| x.name == call.name)
                .is_some_and(|x| x.ends);
            // A dropped reply is not tried again: the player has the fixed line.
            let own = call.name == REPLY.name || call.name == DECLINE.name;
            if ends && (done.ok || own) {
                ended = true;
            }
            told |= done.told;
            results.push(wire::tool_result(&call.id, &done.result, !done.ok));
        }
        let Some(t) = self.talks.get_mut(k) else {
            return;
        };
        t.owed = results;
        let again = tool_use && !ended && !told && t.rounds < MOST_ROUNDS;
        if again {
            // A status asked for: asked again with the results, ahead of the others.
            self.queue.push_front(k.to_owned());
            return;
        }
        t.rounds = 0;
        let how = if declined.is_some() {
            How::Declined
        } else if told {
            How::Ai
        } else {
            How::Fallback
        };
        if !told {
            // Nothing reached the player: the fixed reply, so they are not left waiting.
            helper.say(&who, helper.fixed_reply(), after);
        }
        if how != How::Fallback {
            let a = self.answers.entry(k.to_owned()).or_default();
            a.push_back(now);
            self.spend.replies += 1;
        }
        // The told lines show the reply; the rest is said with the tag.
        let detail = match &declined {
            Some(reason) => reason.clone(),
            None => did
                .iter()
                .filter(|d| !d.starts_with("replied "))
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        };
        helper.answered(
            &who,
            how,
            format!(
                "{} said \"{line}\". Claude {}.",
                who.name,
                if did.is_empty() {
                    "did nothing with it".to_owned()
                } else {
                    did.join(", ")
                }
            ),
            detail,
        );
    }

    /// What the window shows.
    #[must_use]
    pub fn desk(&self) -> AiDesk {
        let s = self.spend();
        AiDesk {
            model: self.settings.model.name().to_owned(),
            replies_today: s.replies,
            today: money(s.today),
            month: money(s.month),
            limit: money(self.settings.daily_limit),
            keywords_why: match self.key {
                KeyState::Missing => {
                    Some("No Claude key is connected, so it answers with keywords.".into())
                }
                KeyState::Refused => {
                    Some("Anthropic refused the Claude key, so it answers with keywords.".into())
                }
                KeyState::Kept => self.last_why.clone(),
            },
            key: self.key,
            cached_percent: meter::cached_percent(&s.usage),
            busy: self.out.len() + self.queue.len(),
        }
    }
}

/// A tool's input checked against its definition: an object holding exactly its parameters, each
/// a string no longer than it takes.
///
/// # Errors
/// Why the call is not carried out, as the model reads it.
pub fn check(call: &Call, tools: &[HelperTool]) -> Result<Map<String, Value>, String> {
    let Some(tool) = tools.iter().find(|t| t.name == call.name) else {
        return Err(format!(
            "There is no tool named {}.",
            clean::heard(&call.name)
        ));
    };
    let Some(input) = call.input.as_object() else {
        return Err("The input was not an object.".into());
    };
    for k in input.keys() {
        if !tool.params.iter().any(|p| p.name == k) {
            return Err(format!(
                "{} takes no parameter {}.",
                tool.name,
                clean::heard(k)
            ));
        }
    }
    for p in tool.params {
        match input.get(p.name) {
            Some(Value::String(s)) if s.chars().count() <= p.longest => {}
            Some(Value::String(_)) => {
                return Err(format!(
                    "{} is longer than {} characters.",
                    p.name, p.longest
                ))
            }
            Some(_) => return Err(format!("{} must be text.", p.name)),
            None => return Err(format!("{} needs {}.", tool.name, p.name)),
        }
    }
    Ok(input.clone())
}

/// What a feature's own tool did, in words: `queue_buffs` as "queued buffs".
fn tool_words(name: &str) -> String {
    match name {
        "queue_buffs" => "queued buffs".to_owned(),
        "status" => "told them where they stand".to_owned(),
        "find_stock" => "looked up the stock".to_owned(),
        other => format!("used {}", other.replace('_', " ")),
    }
}

fn input_words(input: &Map<String, Value>) -> String {
    let parts: Vec<String> = input
        .values()
        .filter_map(Value::as_str)
        .map(clean::heard)
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" {}", parts.join(", "))
    }
}

/// The oldest exchanges dropped: what is left starts at a user turn holding only the player's
/// words, and no answer keeps its thinking.
fn trim(t: &mut Talk) {
    let Some(&cut) = t.starts.get(DROP_EXCHANGES) else {
        return;
    };
    t.messages.drain(..cut);
    t.starts = t.starts[DROP_EXCHANGES..]
        .iter()
        .map(|s| s.saturating_sub(cut))
        .collect();
    for m in &mut t.messages {
        if m["role"] == "assistant" {
            m["content"] = wire::without_thinking(&m["content"]);
        }
    }
    // The first turn's results answered calls that are gone.
    if let Some(first) = t.messages.first_mut() {
        if let Some(blocks) = first["content"].as_array() {
            let kept: Vec<Value> = blocks
                .iter()
                .filter(|b| b["type"] != "tool_result")
                .cloned()
                .collect();
            first["content"] = Value::Array(kept);
        }
    }
    t.facts.clear();
}
