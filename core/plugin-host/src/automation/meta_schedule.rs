//! RynthAi's Meta Manager (RynthSuite `vps/release/2026.12.12.2`, `MetaScheduler.cs` and
//! `RynthAiPlugin.MetaSchedule.cs`), which loads another meta when a timer runs out. A rule waits
//! for a quest's `/myquests` timer, for minutes on the current meta, for every so many minutes,
//! or for a countdown the player starts, and the first due rule from the top wins.
//!
//! The decision is [`Scheduler`], which never touches the game. Here the host feeds it the chat
//! and the bot's state once a frame and carries out what it asks for. It sends its own
//! `/myquests` polls and hides their answers, and it loads the meta it picks as the Meta panel's
//! choice does and turns it on. A switch waits for a safe moment (no fight, loot, buff, portal,
//! vendor, trade or crafting), at most the wait set, and never while the run is stopped unless
//! the player allows it. With Enable RynthSuite off, during a pause and after a stop it sends,
//! hides and switches nothing. The rules are kept in the character's `[meta_schedule]` table, as
//! RynthAi keeps them in the character's `metamanager.json`.
//!
//! RynthAi's quest flag cache ([`QuestTracker`]) reads the same answers, so a quest flag read
//! after the manager's poll is fresh.

mod my_quests;
mod quest_tracker;
mod scheduler;
#[cfg(test)]
mod tests;

pub use my_quests::{parse as parse_my_quests, MyQuestsEntry, MyQuestsLine};
pub use quest_tracker::{QuestRecord, QuestTracker};
pub use scheduler::{
    ago, clamp_poll, meta_matches, num, reason_text, trigger_text, Action, Due, Inputs, QuestState,
    Rule, RuleSettings, ScheduleConfig, ScheduleRuleView, ScheduleView, Scheduler, Trigger,
};

use crate::trace::cat_log;
use pyreal_automation::ActivityState;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_api::LogCat;

use super::metas::MetaAsk;
use super::Native;

/// The character's table the manager is kept in.
pub const SECTION: &str = "meta_schedule";

/// The command the manager sends to read the quests.
pub const MY_QUESTS: &str = "/myquests";

/// A change the panel asks of the manager, one for each of RynthAi's `mm_*` ops.
#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleCmd {
    /// `mm_enabled` turns the manager on or off.
    Enabled(bool),
    /// `mm_poll_minutes` sets how often it sends `/myquests`. A number below 1 is passed over.
    PollMinutes(i32),
    /// `mm_max_wait` sets the longest a switch waits for a safe moment, in seconds.
    MaxWait(i32),
    /// `mm_min_gap` sets the least time between two switches, in seconds.
    MinGap(i32),
    /// `mm_allow_stopped` lets it switch while the run is stopped too.
    AllowStopped(bool),
    /// `mm_add` puts a new rule at the bottom.
    Add(RuleSettings),
    /// `mm_update` gives the rule at this place these settings and re-arms it.
    Update(usize, RuleSettings),
    /// `mm_delete`.
    Delete(usize),
    /// `mm_move` swaps the rule with the one above it (below 0) or below it.
    Move(usize, i32),
    /// `mm_rule_enabled`.
    RuleEnabled(usize, bool),
    /// `mm_countdown_start` starts the countdown for the rule's own minutes, or for these.
    CountdownStart(usize, Option<f64>),
    /// `mm_countdown_stop`.
    CountdownStop(usize),
    /// `mm_reset` re-arms the rule at this place, or every rule.
    Reset(Option<usize>),
    /// `mm_poll_now` sends `/myquests` at the next tick.
    PollNow,
}

impl ScheduleCmd {
    /// The command of one of RynthAi's `mm_*` ops, read as its `ApplyScheduleCommand` reads the
    /// op's index, value and rule. None for an op it passes over, an unknown op, or a rule op with
    /// no rule or a place below 0.
    #[must_use]
    pub fn from_op(op: &str, index: i64, value: &str, rule: Option<RuleSettings>) -> Option<Self> {
        let on = value.trim().eq_ignore_ascii_case("true");
        let n: i32 = value.trim().parse().unwrap_or(0);
        let at = usize::try_from(index).ok();
        Some(match op {
            "mm_enabled" => Self::Enabled(on),
            "mm_poll_minutes" if n > 0 => Self::PollMinutes(n),
            "mm_max_wait" => Self::MaxWait(n),
            "mm_min_gap" => Self::MinGap(n),
            "mm_allow_stopped" => Self::AllowStopped(on),
            "mm_add" => Self::Add(rule?),
            "mm_update" => Self::Update(at?, rule?),
            "mm_delete" => Self::Delete(at?),
            "mm_move" => Self::Move(at?, n),
            "mm_rule_enabled" => Self::RuleEnabled(at?, on),
            "mm_countdown_start" => {
                Self::CountdownStart(at?, value.trim().parse::<f64>().ok().filter(|m| *m > 0.0))
            }
            "mm_countdown_stop" => Self::CountdownStop(at?),
            "mm_reset" => Self::Reset(at),
            "mm_poll_now" => Self::PollNow,
            _ => return None,
        })
    }
}

/// The host's share of the manager, with the decision, the quest flags, and what was noted
/// between two frames.
#[derive(Debug, Default)]
pub struct MetaSchedule {
    pub(super) sched: Scheduler,
    pub(super) quests: QuestTracker,
    /// A `/myquests` went out as a line sent since the last frame (RynthAi's `_mmTypedQuery`).
    typed_query: bool,
    /// The quest refresh sent `/myquests` (RynthAi's `_mmShownQuery`).
    shown_query: bool,
    /// A quest refresh was asked, and whether it is quiet.
    refresh_asked: Option<bool>,
}

impl MetaSchedule {
    /// The manager as the character's `[meta_schedule]` table keeps it.
    #[must_use]
    pub fn read(t: &toml::Table) -> Self {
        let mut m = Self::default();
        m.sched.load(config_of(t));
        m
    }
}

fn int_of(v: Option<&toml::Value>, default: i32) -> i32 {
    v.and_then(toml::Value::as_integer).map_or(default, |n| {
        i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX })
    })
}

fn text_of(t: &toml::Table, key: &str) -> String {
    t.get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The settings in `t`, each missing one at RynthAi's default.
#[must_use]
pub fn config_of(t: &toml::Table) -> ScheduleConfig {
    let d = ScheduleConfig::default();
    let flag = |k: &str, d: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    let rules = t
        .get("rules")
        .and_then(toml::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(toml::Value::as_table)
                .map(|r| Rule::of(rule_of(r)))
                .collect()
        })
        .unwrap_or_default();
    ScheduleConfig {
        enabled: flag("enabled", d.enabled),
        poll_minutes: int_of(t.get("poll_minutes"), d.poll_minutes),
        max_wait_seconds: int_of(t.get("max_wait_seconds"), d.max_wait_seconds),
        min_gap_seconds: int_of(t.get("min_gap_seconds"), d.min_gap_seconds),
        allow_while_stopped: flag("allow_while_stopped", d.allow_while_stopped),
        rules,
    }
}

fn rule_of(t: &toml::Table) -> RuleSettings {
    let d = RuleSettings::default();
    let flag = |k: &str, d: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    let trigger = match t.get("trigger") {
        Some(toml::Value::String(s)) => Trigger::from_key(s).unwrap_or_default(),
        Some(toml::Value::Integer(n)) => Trigger::from_number(*n),
        _ => d.trigger,
    };
    #[allow(clippy::cast_precision_loss)]
    let minutes = match t.get("minutes") {
        Some(toml::Value::Float(f)) => *f,
        Some(toml::Value::Integer(n)) => *n as f64,
        _ => d.minutes,
    };
    RuleSettings {
        enabled: flag("enabled", d.enabled),
        trigger,
        quest: text_of(t, "quest"),
        minutes,
        meta: text_of(t, "meta"),
        only_on_meta: text_of(t, "only_on_meta"),
        repeat: flag("repeat", d.repeat),
        fired: flag("fired", d.fired),
        countdown_ends_unix_ms: t
            .get("countdown_ends_unix_ms")
            .and_then(toml::Value::as_integer)
            .unwrap_or(0),
    }
}

/// The settings as the character's `[meta_schedule]` table keeps them.
#[must_use]
pub fn table_of(c: &ScheduleConfig) -> toml::Table {
    let mut t = toml::Table::new();
    t.insert("enabled".into(), c.enabled.into());
    t.insert("poll_minutes".into(), i64::from(c.poll_minutes).into());
    t.insert(
        "max_wait_seconds".into(),
        i64::from(c.max_wait_seconds).into(),
    );
    t.insert(
        "min_gap_seconds".into(),
        i64::from(c.min_gap_seconds).into(),
    );
    t.insert("allow_while_stopped".into(), c.allow_while_stopped.into());
    let rules: Vec<toml::Value> = c
        .rules
        .iter()
        .map(|r| {
            let s = &r.s;
            let mut rt = toml::Table::new();
            rt.insert("enabled".into(), s.enabled.into());
            rt.insert("trigger".into(), s.trigger.key().into());
            rt.insert("quest".into(), s.quest.as_str().into());
            rt.insert("minutes".into(), s.minutes.into());
            rt.insert("meta".into(), s.meta.as_str().into());
            rt.insert("only_on_meta".into(), s.only_on_meta.as_str().into());
            rt.insert("repeat".into(), s.repeat.into());
            rt.insert("fired".into(), s.fired.into());
            rt.insert(
                "countdown_ends_unix_ms".into(),
                s.countdown_ends_unix_ms.into(),
            );
            toml::Value::Table(rt)
        })
        .collect();
    t.insert("rules".into(), toml::Value::Array(rules));
    t
}

/// Whether `/ra metamgr` with `args` only reads, so anyone may ask it.
#[must_use]
pub fn word_only_reads(args: &[String]) -> bool {
    args.first()
        .is_none_or(|a| a.trim().eq_ignore_ascii_case("status"))
}

/// What one frame of the manager hides and sends.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Ran {
    /// The chat lines to hide, by their place in the frame's chat.
    pub hide: Vec<usize>,
    /// The lines to send as typed.
    pub send: Vec<String>,
}

fn rules_words(n: usize) -> String {
    match n {
        1 => "1 rule".to_owned(),
        n => format!("{n} rules"),
    }
}

/// The meta file in `dir` that `name` names, as RynthAi's `LoadMetaForSchedule` finds it. That is
/// the file itself when it names a `.met` or `.af` that is there, else the name with `.af`, then
/// with `.met`.
///
/// # Errors
/// No name, or no such file (RynthAi's words, which the rule's state shows).
pub fn find_meta_file(dir: Option<&std::path::Path>, name: &str) -> Result<String, String> {
    let want = name.trim();
    if want.is_empty() {
        return Err("no meta named".into());
    }
    let base = want.rsplit(['/', '\\']).next().unwrap_or(want);
    let ext = base
        .rfind('.')
        .map(|d| base[d..].to_ascii_lowercase())
        .unwrap_or_default();
    let is_meta = ext == ".met" || ext == ".af";
    let Some(dir) = dir else {
        return Err("not found in the Meta folder".into());
    };
    if is_meta && dir.join(base).is_file() {
        return Ok(base.to_owned());
    }
    let stem = if is_meta {
        &base[..base.len() - ext.len()]
    } else {
        base
    };
    for e in [".af", ".met"] {
        let candidate = format!("{stem}{e}");
        if dir.join(&candidate).is_file() {
            return Ok(candidate);
        }
    }
    Err("not found in the Meta folder".into())
}

impl Native {
    /// The time the manager reads, Unix milliseconds on the engine's wall clock.
    fn schedule_now(&self) -> i64 {
        i64::try_from(self.clock.wall().unix_ms).unwrap_or(i64::MAX)
    }

    /// A change the Meta panel's Schedule view asks for, kept at once.
    ///
    /// # Errors
    /// The command names a rule there is none of.
    pub fn meta_schedule_cmd(&mut self, c: ScheduleCmd) -> Result<(), String> {
        let now = self.schedule_now();
        let s = &mut self.meta_schedule.sched;
        let count = s.config().rules.len();
        let rule = |i: usize| {
            if i < count {
                Ok(i)
            } else {
                Err(format!("There is no rule {}.", i + 1))
            }
        };
        match c {
            ScheduleCmd::Enabled(on) => s.set_enabled(on),
            ScheduleCmd::PollMinutes(n) => {
                if n > 0 {
                    s.set_poll_minutes(n);
                }
            }
            ScheduleCmd::MaxWait(n) => s.set_max_wait_seconds(n),
            ScheduleCmd::MinGap(n) => s.set_min_gap_seconds(n),
            ScheduleCmd::AllowStopped(on) => s.set_allow_while_stopped(on),
            ScheduleCmd::Add(r) => s.add_rule(&r),
            ScheduleCmd::Update(i, r) => {
                s.update_rule(rule(i)?, &r);
            }
            ScheduleCmd::Delete(i) => {
                s.delete_rule(rule(i)?);
            }
            ScheduleCmd::Move(i, d) => {
                s.move_rule(rule(i)?, d);
            }
            ScheduleCmd::RuleEnabled(i, on) => {
                s.set_rule_enabled(rule(i)?, on);
            }
            ScheduleCmd::CountdownStart(i, m) => {
                s.start_countdown(rule(i)?, m, now);
            }
            ScheduleCmd::CountdownStop(i) => {
                s.stop_countdown(rule(i)?);
            }
            ScheduleCmd::Reset(None) => {
                for i in 0..count {
                    s.reset_rule(i);
                }
            }
            ScheduleCmd::Reset(Some(i)) => {
                s.reset_rule(rule(i)?);
            }
            ScheduleCmd::PollNow => s.request_poll(),
        }
        self.keep_meta_schedule();
        Ok(())
    }

    /// What the Meta panel's Schedule view shows.
    #[must_use]
    pub fn meta_schedule_view(&self) -> ScheduleView {
        self.meta_schedule.sched.view(
            self.schedule_now(),
            self.metas.chosen.as_deref().unwrap_or_default(),
        )
    }

    /// A line the client sent as typed (RynthAi's chat bar). A `/myquests` among them is someone
    /// asking, whose answer shows, unless it is the manager's own poll coming back.
    pub fn meta_schedule_note_sent(&mut self, line: &str) {
        let t = line.trim();
        let asks = t.eq_ignore_ascii_case(MY_QUESTS)
            || t.get(..MY_QUESTS.len() + 1)
                .is_some_and(|h| h.eq_ignore_ascii_case("/myquests "));
        if asks {
            self.meta_schedule.typed_query = true;
        }
    }

    /// RynthAi's quest refresh sends `/myquests` at the next frame and reads its answer into the quest
    /// flags. `quiet` lets those lines be hidden. The manager shows that answer.
    pub fn quest_refresh(&mut self, quiet: bool) {
        self.meta_schedule.refresh_asked = Some(quiet);
    }

    /// The quest flags the last `/myquests` answers gave.
    #[must_use]
    pub fn quest_tracker(&self) -> &QuestTracker {
        &self.meta_schedule.quests
    }

    /// Why a meta switch must wait now, or none when it is safe (RynthAi's `MetaSwitchBlocker`).
    fn meta_switch_blocker(&self, portal: bool) -> Option<&'static str> {
        let e = &self.engine;
        let state = |id: &str| e.state_of(id);
        let at_work = |id: &str| {
            matches!(
                state(id),
                Some(ActivityState::Running | ActivityState::WaitingForServer)
            )
        };
        let wants = |id: &str| matches!(state(id), Some(ActivityState::Wanting));
        let has_turn = |id: &str| e.current() == Some(id);
        if has_turn("auto-combat")
            || at_work("auto-combat")
            || (e.is_on(BotFeature::Combat)
                && (wants("auto-combat") || self.combat.target().is_some()))
        {
            return Some("combat");
        }
        if has_turn("auto-loot") || at_work("auto-loot") || wants("auto-loot") {
            return Some("looting");
        }
        if has_turn("auto-buff") || at_work("auto-buff") {
            return Some("buffing");
        }
        if portal {
            return Some("a portal");
        }
        if self.vendoring.core.holds(self.clock.now())
            || wants("auto-trade")
            || at_work("auto-trade")
        {
            return Some("a vendor or trade");
        }
        if self.combat.crafting() {
            return Some("crafting");
        }
        None
    }

    /// Why the manager does nothing now, if it does nothing. Enable RynthSuite is off, the run is
    /// paused, or it was stopped and the player has started nothing since.
    pub(super) fn meta_schedule_hold(&self) -> Option<&'static str> {
        use pyreal_automation::Phase;
        if !self.engine.is_allowed() {
            return Some("RynthSuite off");
        }
        match self.engine.phase() {
            Phase::Paused { .. } => Some("macro paused"),
            Phase::Stopped(_) => Some("macro stopped"),
            Phase::Off | Phase::Running => None,
        }
    }

    /// Load `name` from the Meta folder as the Meta panel's choice does, and turn it on. The
    /// manager's switch is not the player's input.
    fn meta_schedule_load(&mut self, name: &str) -> Result<(), String> {
        let file = find_meta_file(self.metas.dir.as_deref(), name)?;
        self.meta_ask_by(MetaAsk::Choose(file), false)?;
        self.meta_ask_by(MetaAsk::Switch(true), false)
    }

    /// The manager's settings written to the character's `[meta_schedule]` table when they
    /// changed.
    pub(super) fn keep_meta_schedule(&mut self) {
        if !self.meta_schedule.sched.consume_dirty() || self.files.is_none() {
            return;
        }
        let t = table_of(self.meta_schedule.sched.config());
        self.doc.set_section(SECTION, t);
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::Meta,
                "The Meta Manager's rules were not kept: {e}"
            );
        }
    }

    /// One frame of the manager. It reads the frame's chat, sends its polls and loads the meta it
    /// picks. Run before the chosen meta is kept, so a switch is kept the same frame.
    pub(super) fn meta_schedule_step(
        &mut self,
        frame: &HookFrame<'_>,
        chat_out: &mut Vec<String>,
        hidden: &mut Vec<usize>,
    ) {
        let now = self.schedule_now();
        let chat: Vec<&str> = frame.chat.iter().map(|l| l.body.as_str()).collect();
        let ran = self.meta_schedule_run(
            now,
            &chat,
            frame.world.player.is_some(),
            frame.session.portal_space,
        );
        for i in ran.hide {
            if !hidden.contains(&i) {
                hidden.push(i);
            }
        }
        chat_out.extend(ran.send);
    }

    /// [`Self::meta_schedule_step`] on plain facts. They are the time, this frame's chat lines,
    /// whether the character is in the world and whether it is in portal space.
    pub(super) fn meta_schedule_run(
        &mut self,
        now: i64,
        chat: &[&str],
        in_world: bool,
        portal: bool,
    ) -> Ran {
        let mut ran = Ran::default();
        let held = self.meta_schedule_hold();
        self.drain_query_flags(now);
        for (i, text) in chat.iter().enumerate() {
            // Only the answer to the manager's own poll is hidden, and nothing while it is held.
            // The quest flags read every line too, and their quiet refresh hides nothing, as in
            // RynthAi.
            if self.meta_schedule.sched.on_chat_line(text, now) && held.is_none() {
                ran.hide.push(i);
            }
            self.meta_schedule.quests.on_chat_line(text, now);
        }
        self.meta_schedule.quests.tick(now);
        if let Some(quiet) = self.meta_schedule.refresh_asked.take() {
            if self
                .meta_schedule
                .quests
                .refresh(quiet, held.is_none(), now)
            {
                self.meta_schedule.shown_query = true;
                ran.send.push(MY_QUESTS.to_owned());
            }
        }
        self.drain_query_flags(now);

        let running =
            self.engine.is_allowed() && self.engine.phase() == pyreal_automation::Phase::Running;
        let blocker = self.meta_switch_blocker(portal);
        let current = self.metas.chosen.clone().unwrap_or_default();
        let inputs = Inputs {
            in_world,
            macro_running: running,
            current_meta: &current,
            blocker,
            can_poll: true,
            held,
        };
        match self.meta_schedule.sched.tick(now, &inputs) {
            Action::None => {}
            Action::SendPoll => {
                // The quest flags read the same answer.
                self.meta_schedule.quests.expect_reply(now);
                ran.send.push(MY_QUESTS.to_owned());
            }
            Action::LoadMeta {
                rule,
                meta,
                why,
                waited_for,
                ..
            } => match self.meta_schedule_load(&meta) {
                Ok(()) => self.world.told.push(match waited_for {
                    Some(b) => format!(
                        "The Meta Manager waited {} s for {b} and is loading {meta} ({why}).",
                        self.meta_schedule.sched.config().max_wait_seconds
                    ),
                    None => format!("The Meta Manager is loading {meta} ({why})."),
                }),
                Err(error) => {
                    self.meta_schedule.sched.report_load_failed(rule, &error);
                    self.world.told.push(format!(
                        "The Meta Manager can't load {meta} for rule {} ({error}). The rule is paused until you edit or reset it.",
                        rule + 1
                    ));
                }
            },
        }
        self.keep_meta_schedule();
        ran
    }

    fn drain_query_flags(&mut self, now: i64) {
        let m = &mut self.meta_schedule;
        if std::mem::take(&mut m.shown_query) {
            m.sched.note_shown_query(now);
        }
        if std::mem::take(&mut m.typed_query) {
            m.sched.note_typed_query(now);
        }
    }

    /// RynthAi's `/ra metamgr` with the words after it.
    ///
    /// # Errors
    /// A word it does not take, or a rule there is none of.
    pub fn meta_manager_word(&mut self, args: &[String]) -> Result<String, String> {
        let now = self.schedule_now();
        let sub = args
            .first()
            .map_or_else(|| "status".to_owned(), |a| a.trim().to_lowercase());
        let current = self.metas.chosen.clone().unwrap_or_default();
        let r = self.metamgr(&sub, args, now, &current);
        self.keep_meta_schedule();
        r
    }

    fn metamgr(
        &mut self,
        sub: &str,
        args: &[String],
        now: i64,
        current: &str,
    ) -> Result<String, String> {
        let s = &mut self.meta_schedule.sched;
        let count = s.config().rules.len();
        match sub {
            "on" | "off" => {
                s.set_enabled(sub == "on");
                Ok(if sub == "on" {
                    format!("The Meta Manager is on with {}.", rules_words(count))
                } else {
                    "The Meta Manager is off.".to_owned()
                })
            }
            "poll" => {
                if let Some(a) = args.get(1) {
                    return match a.trim().parse::<i32>() {
                        Ok(m) => {
                            s.set_poll_minutes(m);
                            Ok(format!(
                                "The Meta Manager polls /myquests every {} min.",
                                s.config().poll_minutes
                            ))
                        }
                        Err(_) => Err("/ra metamgr poll takes a number of minutes.".to_owned()),
                    };
                }
                s.request_poll();
                Ok(if !s.config().enabled {
                    "The Meta Manager is off. It polls only while it is on.".to_owned()
                } else if !s.has_quest_rules() {
                    "The Meta Manager has no quest rules, so there is nothing to poll for."
                        .to_owned()
                } else {
                    "The Meta Manager is checking /myquests now.".to_owned()
                })
            }
            "start" | "stop" | "reset" => {
                let Some(which) = args.get(1) else {
                    return Err(match sub {
                        "start" => "/ra metamgr start takes a rule number, and minutes if the countdown should run for another time.",
                        "reset" => "/ra metamgr reset takes a rule number, or all.",
                        _ => "/ra metamgr stop takes a rule number.",
                    }
                    .to_owned());
                };
                if sub == "reset" && which.trim().eq_ignore_ascii_case("all") {
                    for i in 0..count {
                        s.reset_rule(i);
                    }
                    return Ok("The Meta Manager re-armed every rule.".to_owned());
                }
                let n = which
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=count).contains(n))
                    .ok_or_else(|| {
                        format!(
                            "The Meta Manager has no rule {}. It has {}.",
                            which.trim(),
                            rules_words(count)
                        )
                    })?;
                let i = n - 1;
                Ok(match sub {
                    "start" => {
                        let mins = args
                            .get(2)
                            .and_then(|m| m.trim().parse::<f64>().ok())
                            .filter(|m| *m > 0.0);
                        let shown = mins.unwrap_or(s.config().rules[i].s.minutes);
                        if s.start_countdown(i, mins, now) {
                            format!("Rule {n}'s countdown started for {} min.", num(shown))
                        } else {
                            format!("Rule {n} is not a countdown.")
                        }
                    }
                    "stop" => {
                        if s.stop_countdown(i) {
                            format!("Rule {n}'s countdown stopped.")
                        } else {
                            format!("Rule {n} has no countdown running.")
                        }
                    }
                    _ => {
                        s.reset_rule(i);
                        format!("Rule {n} is re-armed.")
                    }
                })
            }
            "status" => {
                let lines = s.status_lines(now, current);
                self.world.told.extend(lines);
                Ok(String::new())
            }
            _ => Err(
                "/ra metamgr takes on, off, status, poll with minutes or none, start, stop or reset."
                    .to_owned(),
            ),
        }
    }
}
