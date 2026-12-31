//! What RynthOracle keeps between frames, and what it does whether its windows are open or not:
//! the quest flags read from the chat, the timers' alerts, the Void spells and the saved files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

use pyreal_rynth_oracle::book::Book;
use pyreal_rynth_oracle::catalog::{server_pack, Catalog, Pack, Quest};
use pyreal_rynth_oracle::command::{Command, GuideList, Kind, Tab, WikiWord, USAGE};
use pyreal_rynth_oracle::files::{self, Files};
use pyreal_rynth_oracle::flags::{FlagStore, Line};
use pyreal_rynth_oracle::guide::{stamp_from_chat, stamp_key, Guide};
use pyreal_rynth_oracle::progress::{flags_by_stamp, KillChat, Progress};
use pyreal_rynth_oracle::settings::Settings;
use pyreal_rynth_oracle::timer::{state as timer_state, TimerState, Watcher};
use pyreal_rynth_oracle::void::{family_of, Tracker, SURGE_OF_DESTRUCTION};
use pyreal_rynth_oracle::{feed, trackers};

use super::ask::AskPage;
use super::guide::GuidePage;
use super::lists::{CantripsPage, TitlesPage};
use super::page::Pages;
use super::quests::QuestsPage;
use crate::ui::game::GameState;
use crate::ui::panels::dreamweave::from_server;
use crate::ui::panels::rynth_settings::ABOUT_TAB;
use crate::ui::panels::translate::{KeyAnswer, KeyAsk};
use crate::ui::quiet::{answers_quests, quest_line};

/// From the login to the day's looks at the wiki and the quest list, in milliseconds.
const READ_DELAY: u64 = 6_000;
/// How long the quest book waits for the world's name.
const BOOK_WAIT: u64 = 15_000;
/// The least time between two reads the window asks for by itself.
const REREAD_GAP: u64 = 60_000;
/// An alert whose flags are older than this waits for a fresh read, in seconds.
const ALERT_AGE: i64 = 120;
/// How long it waits.
const ALERT_WAIT: u64 = 120_000;
/// The Void Magic skill.
const VOID_MAGIC: u32 = 43;

/// What the windows ask of the web and the secret store, for the host to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum WebAsk {
    /// Read the wiki's pages edited since `old`, and keep the guide in `save`.
    Wiki {
        old: Arc<Guide>,
        now: i64,
        save: PathBuf,
    },
    StopWiki,
    /// Look for a newer quest list than this.
    QuestList(Option<String>),
    /// A question for the player's own AI provider.
    Ai {
        id: u64,
        url: String,
        key: String,
        body: String,
    },
    Key(KeyAsk),
}

/// What came of a [`WebAsk`].
#[derive(Debug, Clone, PartialEq)]
pub enum WebAnswer {
    /// What the wiki's read is on.
    WikiStatus(String),
    /// The guide read and how many pages were fetched, or why not.
    Wiki(Result<(Guide, usize), String>),
    /// A newer list when there is one, and what to say.
    QuestList(Option<String>, String),
    Ai {
        id: u64,
        result: Result<(u16, String), String>,
    },
    Key(KeyAnswer),
}

/// What the state asks of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Send the quests command, its reply hidden or shown.
    Quests {
        quiet: bool,
    },
    Open(Pane),
    /// One the player didn't ask for: it opens behind the window in use.
    OpenBehind(Pane),
    Close(Pane),
    /// RynthSuite Settings on the tab of this name.
    Settings(&'static str),
}

/// One of the three windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Main,
    Timers,
    Void,
}

/// Which windows are open this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Panes {
    pub main: bool,
    pub timers: bool,
    pub void: bool,
}

/// RynthOracle's state.
#[derive(Debug, Default)]
pub struct Oracle {
    pub settings: Settings,
    pub flags: FlagStore,
    pub catalog: Catalog,
    pub book: Book,
    pub guide: Arc<Guide>,
    pub guide_revision: u32,
    pub stamps: HashSet<String>,
    pub stamp_revision: u32,
    pub kills: KillChat,
    by_stamp: HashMap<String, String>,
    pub void: Tracker,
    watcher: Watcher,
    pub files: Option<Files>,
    /// A character is in the world.
    pub in_world: bool,
    /// The world's rules leave no `/myquests`: a Refresh sends nothing either.
    pub denied: bool,
    who: (String, String),
    /// The server it is on, where Pyreal knows it.
    server: Option<String>,
    login_ms: u64,
    next_reread: u64,
    next_second: u64,
    /// Alerts waiting for a fresh read, since when, and the read they were seen in.
    held: Vec<Quest>,
    held_since: u64,
    held_read: Option<i64>,
    void_decided: bool,
    wiki_decided: bool,
    seen_flags: u32,
    /// Unix time, the milliseconds since the interface came up and the player's zone.
    pub now: i64,
    pub now_ms: u64,
    pub offset: i32,
    pub shown: Panes,
    guide_file: Option<JoinHandle<Option<Guide>>>,
    pub wiki_running: bool,
    pub wiki_status: String,
    pub list_checking: bool,
    pub list_message: String,
    /// The player's AI key, once the secret store gave it.
    pub key: Option<String>,
    key_asked: bool,
    /// The secret store still owes an answer.
    pub(super) key_waits: bool,
    pub key_message: String,
    pub outbox: Vec<WebAsk>,
    pub wants: Vec<Want>,
    /// Lines for the chat, told only to the player.
    pub said: Vec<String>,
    pub pages: Pages,
    pub quests_page: QuestsPage,
    pub titles_page: TitlesPage,
    pub cantrips_page: CantripsPage,
    pub guide_page: GuidePage,
    pub ask_page: AskPage,
}

impl Oracle {
    /// Reads and keeps its files in the suite's folder `suite`.
    pub fn set_folder(&mut self, suite: &Path) {
        let files = Files::new(suite);
        if self.files.as_ref() == Some(&files) {
            return;
        }
        if let Some(text) = files::read(&files.settings()) {
            self.settings = Settings::parse(&text);
        }
        let guide = files.wiki_guide();
        self.guide_file = Some(std::thread::spawn(move || {
            Some(Guide::parse(&files::read(&guide)?))
        }));
        self.files = Some(files);
        self.load_catalog();
    }

    pub fn save(&self) {
        if let Some(f) = &self.files {
            if let Err(e) = files::write(&f.settings(), &self.settings.to_json()) {
                tracing::warn!("RynthOracle's settings were not saved: {e}");
            }
        }
    }

    /// A line in the chat.
    pub fn print(&mut self, text: &str) {
        self.said.push(format!("[RynthOracle] {text}"));
    }

    /// The quest list for the character's server, from its files.
    pub fn load_catalog(&mut self) {
        let list = self
            .files
            .as_ref()
            .and_then(|f| files::read(&f.quest_list()));
        let id = self.server.as_deref();
        let pack = id.and_then(|id| self.own_pack(id).or_else(|| server_pack(id)));
        self.catalog.load(list.as_deref(), pack.as_ref());
        self.catalog.sync_discoveries(&self.flags);
    }

    /// The player's own quest pack for a server, in place of the one that comes with Pyreal.
    fn own_pack(&self, id: &str) -> Option<Pack> {
        let csv = files::read(&self.files.as_ref()?.pack(id))?;
        let tag = server_pack(id).map_or_else(|| id.to_owned(), |p| p.tag);
        Some(Pack {
            tag,
            csv,
            from: format!("your quests.{id}.csv"),
        })
    }

    pub fn progress(&self) -> Progress<'_> {
        Progress {
            flags: &self.flags,
            stamped: &self.stamps,
            kills: &self.kills,
            by_stamp: &self.by_stamp,
            now: self.now,
        }
    }

    /// Asks for the quest flags; whether the request goes out.
    pub fn request(&mut self) -> bool {
        if !self.in_world || self.denied || !self.flags.request(self.now_ms) {
            return false;
        }
        self.wants.push(Want::Quests {
            quiet: self.settings.hide_replies,
        });
        true
    }

    /// One frame, whichever windows are open.
    pub fn follow(&mut self, state: &GameState, time: f64, shown: Panes) {
        self.now = i64::try_from(state.wall).unwrap_or(0);
        self.now_ms = u64::try_from(pyreal_primitives::num::to_i64_f64(time * 1000.0)).unwrap_or(0);
        self.offset = state.utc_offset;
        self.shown = shown;
        self.take_guide_file();
        let in_world = state.in_world && !state.name.is_empty();
        let world = state.world.clone().unwrap_or_default();
        if in_world && (!self.in_world || self.who.0 != state.name) {
            self.log_in(state);
        } else if !in_world && self.in_world {
            self.log_out();
        }
        if !self.in_world {
            return;
        }
        self.who.1 = world;
        self.remember_windows();
        for line in state.new_chat.iter().filter(|l| from_server(l.chat_type)) {
            let text = crate::ui::hud::chat_links(&line.text).0;
            for text in text.split('\n') {
                self.hear(text.trim_end_matches('\r'), state);
            }
        }
        self.denied = state.wire_1999 || !state.allows_feature("quest_timers");
        self.flags.tick(self.now_ms, self.now);
        if self.flags.revision != self.seen_flags {
            self.seen_flags = self.flags.revision;
            self.catalog.sync_discoveries(&self.flags);
            self.by_stamp = flags_by_stamp(&self.flags);
        }
        self.read_flags(state);
        self.start_reads();
        if self.now_ms >= self.next_second {
            self.next_second = self.now_ms + 1_000;
            self.void.remove_expired(self.now_ms);
            self.load_book();
            self.announce();
            self.offer_void(state);
        }
    }

    fn take_guide_file(&mut self) {
        if self
            .guide_file
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            let read = self.guide_file.take().and_then(|j| j.join().ok()).flatten();
            if let Some(g) = read {
                self.set_guide(g);
            }
            self.wiki_status = self.guide_summary();
        }
    }

    fn set_guide(&mut self, g: Guide) {
        self.guide = Arc::new(g);
        self.guide_revision += 1;
    }

    fn guide_summary(&self) -> String {
        if self.guide.is_empty() {
            "not read yet".into()
        } else {
            feed::summary(&self.guide, self.offset)
        }
    }

    /// Empties what belongs to one character's time in the world.
    fn forget(&mut self) {
        self.flags.clear();
        self.void.clear();
        self.stamps.clear();
        self.stamp_revision += 1;
        self.kills.clear();
        self.book.clear();
        self.watcher.reset();
        self.held.clear();
        self.by_stamp.clear();
        self.next_reread = 0;
    }

    fn log_in(&mut self, state: &GameState) {
        self.forget();
        self.in_world = true;
        self.who = (state.name.clone(), String::new());
        self.login_ms = self.now_ms;
        self.next_second = self.now_ms;
        self.void_decided = false;
        self.wiki_decided = false;
        self.server.clone_from(&state.server_id);
        self.load_catalog();
        for (open, pane) in [
            (self.settings.main_open, Pane::Main),
            (self.settings.timers_open, Pane::Timers),
        ] {
            if open {
                self.wants.push(Want::OpenBehind(pane));
            }
        }
        // The windows left open come up this frame, not as the player's choice.
        self.shown.main |= self.settings.main_open;
        self.shown.timers |= self.settings.timers_open;
    }

    fn log_out(&mut self) {
        self.in_world = false;
        self.forget();
        for pane in [Pane::Main, Pane::Timers, Pane::Void] {
            self.wants.push(Want::Close(pane));
        }
    }

    /// Whether the two windows are open is kept for the next login.
    fn remember_windows(&mut self) {
        let was = (self.settings.main_open, self.settings.timers_open);
        let is = (self.shown.main, self.shown.timers);
        if was != is {
            (self.settings.main_open, self.settings.timers_open) = is;
            self.save();
        }
    }

    fn hear(&mut self, text: &str, state: &GameState) {
        let mut line = self.flags.on_chat_line(text, self.now_ms);
        if line == Line::None {
            // A world whose log is written another way, put as `/myquests` puts it.
            if let Some(q) = quest_line(text) {
                let as_flag = format!(
                    "{} - {} solves ({})\"{}\" {} {}",
                    q.name, q.solves, q.last, q.message, q.max_solves, q.min_delta
                );
                line = self.flags.on_chat_line(&as_flag, self.now_ms);
            }
        }
        if line != Line::None {
            return;
        }
        let text = text.trim();
        if let Some(stamp) = stamp_from_chat(text) {
            if self.stamps.insert(stamp_key(stamp)) {
                self.stamp_revision += 1;
            }
            return;
        }
        if self.kills.on_chat_line(text, self.now) {
            if self.shown.main && self.kill_tasks_showing() {
                self.flags.reread_wanted = true;
            }
            return;
        }
        let table = state.spell_table.as_deref();
        let family = |name: &str| {
            table?
                .spells
                .iter()
                .find(|(id, s)| s.name == name && family_of(**id).is_some())
                .and_then(|(id, _)| family_of(*id))
        };
        let selected = state.target.as_ref().map(|t| (t.id.0, t.name.as_str()));
        let surge = state
            .effects
            .iter()
            .any(|e| e.spell == SURGE_OF_DESTRUCTION);
        self.void
            .on_chat_line(text, self.now_ms, family, selected, surge);
    }

    fn kill_tasks_showing(&self) -> bool {
        self.tab() == Tab::Guide && self.guide_page.list == GuideList::KillTasks
    }

    pub fn tab(&self) -> Tab {
        Tab::named(&self.settings.tab)
    }

    pub fn show_tab(&mut self, tab: Tab) {
        if self.tab() != tab {
            tab.name().clone_into(&mut self.settings.tab);
            self.save();
        }
        self.pages.menu = None;
    }

    /// The quest flags' reads the window makes by itself. The one at login is Pyreal's own ask
    /// ([`crate::ui::quiet::SignInAsk`]), whose answer is heard as any is.
    fn read_flags(&mut self, state: &GameState) {
        if !answers_quests(state) {
            self.flags.server_disabled = true;
        }
        let arriving = state.teleporting || state.entering || state.player_id.is_none();
        let quiet = self.settings.hide_replies && state.allows_feature("quiet_replies");
        if self.flags.server_disabled || arriving || !quiet {
            return;
        }
        if self.now_ms >= self.next_reread
            && self.flags.needs_reread(self.now, self.timers_on_screen())
        {
            self.next_reread = self.now_ms + REREAD_GAP;
            self.request();
        }
    }

    fn timers_on_screen(&self) -> bool {
        self.shown.timers
            || self.shown.main
                && matches!(
                    self.tab(),
                    Tab::Quests | Tab::Guide | Tab::Augs | Tab::Society
                )
    }

    /// The day's looks at the wiki and the quest list, while the player has them on.
    fn start_reads(&mut self) {
        if !self.wiki_decided
            && self.guide_file.is_none()
            && self.now_ms.saturating_sub(self.login_ms) >= READ_DELAY
        {
            self.wiki_decided = true;
            let s = &self.settings;
            if s.wiki_on && s.wiki_daily && feed::due(&self.guide, self.now) {
                self.start_wiki();
            }
        }
        let last = self.settings.last_list_check;
        if self.settings.check_list_daily
            && !self.list_checking
            && last.is_none_or(|at| self.now - at >= feed::REFRESH_AFTER)
        {
            self.check_list();
        }
    }

    fn start_wiki(&mut self) -> bool {
        let Some(f) = self.files.as_ref().filter(|_| !self.wiki_running) else {
            return false;
        };
        self.outbox.push(WebAsk::Wiki {
            old: Arc::clone(&self.guide),
            now: self.now,
            save: f.wiki_guide(),
        });
        self.wiki_running = true;
        "starting".clone_into(&mut self.wiki_status);
        true
    }

    pub fn check_list(&mut self) {
        self.settings.last_list_check = Some(self.now);
        self.save();
        self.list_message.clear();
        self.list_checking = true;
        let have = self
            .files
            .as_ref()
            .and_then(|f| files::read(&f.quest_list()));
        self.outbox.push(WebAsk::QuestList(have));
    }

    /// Goes back to the quest list that comes with Pyreal.
    pub fn use_bundled_list(&mut self) {
        let Some(path) = self.files.as_ref().map(Files::quest_list) else {
            return;
        };
        self.list_message = match std::fs::remove_file(path) {
            Ok(()) => "Using the bundled quest list.".into(),
            Err(e) => format!("Couldn't remove the downloaded list: {e}"),
        };
        self.load_catalog();
    }

    /// The feed turned on or off: what to say.
    pub fn set_wiki(&mut self, on: bool) -> String {
        if self.settings.wiki_on == on {
            return if on {
                format!(
                    "The AC Community Wiki feed is already on. {}",
                    self.wiki_words()
                )
            } else {
                "The AC Community Wiki feed is already off: nothing is fetched.".into()
            };
        }
        self.settings.wiki_on = on;
        self.save();
        if !on {
            if std::mem::take(&mut self.wiki_running) {
                self.outbox.push(WebAsk::StopWiki);
            }
            self.wiki_status = self.guide_summary();
            return "AC Community Wiki feed off: nothing more is fetched (the copy already saved stays in the Guide tab).".into();
        }
        let started = if self.start_wiki() {
            "Reading it now."
        } else {
            "A read is already under way."
        };
        format!(
            "AC Community Wiki feed on. It reads {} {started}",
            feed::WHAT_IT_READS
        )
    }

    /// Reads the wiki now: what to say.
    pub fn read_wiki(&mut self) -> String {
        if !self.settings.wiki_on {
            return format!("The AC Community Wiki feed is off, so nothing is fetched. Turn it on first (the Guide page of RynthSuite Settings, or /ro wiki on). It reads {}", feed::WHAT_IT_READS);
        }
        if self.wiki_running {
            return format!(
                "The AC Community Wiki is being read already: {}.",
                self.wiki_status
            );
        }
        if self.start_wiki() {
            format!(
                "Reading the AC Community Wiki ({}): only the pages edited since the last read.",
                feed::HOST
            )
        } else {
            "Couldn't start reading the AC Community Wiki.".into()
        }
    }

    fn wiki_words(&self) -> String {
        let lead = if self.settings.wiki_on {
            "On: "
        } else {
            "Off (nothing is fetched). Saved copy: "
        };
        format!("{lead}{}.", self.wiki_status)
    }

    /// Whether an answer to a [`WebAsk`] is still to come.
    pub fn waits_on_web(&self) -> bool {
        self.wiki_running || self.list_checking || self.key_waits || self.ask_page.waits()
    }

    /// The host's answer to a [`WebAsk`].
    pub fn answered(&mut self, answer: WebAnswer) {
        match answer {
            WebAnswer::WikiStatus(s) if self.wiki_running => self.wiki_status = s,
            // One read stopped is no longer wanted.
            WebAnswer::WikiStatus(_) => {}
            WebAnswer::Wiki(_) if !self.wiki_running => {}
            WebAnswer::Wiki(Ok((g, _))) => {
                self.wiki_running = false;
                self.set_guide(g);
                self.wiki_status = self.guide_summary();
            }
            WebAnswer::Wiki(Err(why)) => {
                self.wiki_running = false;
                self.wiki_status = format!("couldn't read it: {why}");
            }
            WebAnswer::QuestList(list, says) => {
                self.list_checking = false;
                self.list_message = says;
                if let (Some(list), Some(f)) = (list, &self.files) {
                    if let Err(e) = files::write(&f.quest_list(), &list) {
                        self.list_message = format!("Couldn't save the quest list: {e}");
                    }
                    self.load_catalog();
                }
            }
            WebAnswer::Ai { id, result } => self.ask_page.answered(id, result),
            WebAnswer::Key(answer) => self.key_answered(answer),
        }
    }

    fn key_answered(&mut self, answer: KeyAnswer) {
        self.key_waits = false;
        match answer {
            KeyAnswer::Read(Ok(key)) => self.key = key,
            KeyAnswer::Kept(key, Ok(())) => self.key = Some(key).filter(|k| !k.is_empty()),
            KeyAnswer::Read(Err(why)) | KeyAnswer::Kept(_, Err(why)) => self.key_message = why,
        }
    }

    /// Asks the secret store for the player's key, once.
    pub fn want_key(&mut self) {
        if !std::mem::replace(&mut self.key_asked, true) {
            self.key_waits = true;
            self.outbox.push(WebAsk::Key(KeyAsk::Read));
        }
    }

    /// Loads the character's own file once the world's name is known.
    fn load_book(&mut self) {
        let waited = self.now_ms.saturating_sub(self.login_ms) >= BOOK_WAIT;
        if self.book.loaded() || self.who.1.is_empty() && !waited {
            return;
        }
        let Some(files) = &self.files else {
            return;
        };
        let world = if self.who.1.is_empty() {
            "default"
        } else {
            &self.who.1
        };
        let path = files.book(world, &self.who.0);
        if let Some(note) = self.book.load(path, world, &self.who.0) {
            self.print(&note);
        }
    }

    /// Says which quests came off their timers.
    fn announce(&mut self) {
        if !self.settings.alert_timers || !self.book.loaded() {
            self.watcher.reset();
            self.held.clear();
            return;
        }
        let watch = (!self.settings.alert_all).then(|| self.book.tracked());
        let ready = self
            .watcher
            .check(&self.flags, &self.catalog, watch, self.now);
        // The quest may have been done again since an old read.
        let old = self
            .flags
            .last_read
            .is_some_and(|at| self.now - at > ALERT_AGE);
        let confirm = old && self.settings.hide_replies && !self.flags.server_disabled;
        if confirm && !ready.is_empty() {
            self.flags.reread_wanted = true;
            if self.held.is_empty() {
                self.held_since = self.now_ms;
                self.held_read = self.flags.last_read;
            }
            for q in ready {
                if !self.held.iter().any(|h| h.flag == q.flag) {
                    self.held.push(q);
                }
            }
        } else {
            for q in ready {
                self.say_ready(&q);
            }
        }
        let fresh = self.flags.last_read > self.held_read;
        if self.held.is_empty()
            || !fresh && self.now_ms.saturating_sub(self.held_since) < ALERT_WAIT
        {
            return;
        }
        for q in std::mem::take(&mut self.held) {
            if !fresh || timer_state(&q, &self.flags, self.now).0 == TimerState::Ready {
                self.say_ready(&q);
            }
        }
    }

    fn say_ready(&mut self, q: &Quest) {
        self.print(&format!("Quest ready again: {}", q.label()));
    }

    /// The Void window comes up once a login for a character with Void Magic.
    fn offer_void(&mut self, state: &GameState) {
        if self.void_decided || state.skills.is_empty() {
            return;
        }
        self.void_decided = true;
        if self.settings.auto_void_window && knows(state, VOID_MAGIC) {
            self.wants.push(Want::OpenBehind(Pane::Void));
        }
    }

    /// Prints what is known of a quest.
    pub fn print_quest(&mut self, q: &Quest) {
        let or = |text: &str, none: &str| {
            if text.is_empty() {
                format!("{}: {none}", q.flag)
            } else {
                format!("{}: {text}", q.flag)
            }
        };
        let status = q.status(&self.flags, self.now);
        let status = if q.is_complete(&self.flags) {
            &status
        } else {
            "not done"
        };
        let name = if q.is_new && q.name.is_empty() {
            "Not in the quest list"
        } else {
            q.display_name()
        };
        let mut lines = vec![
            format!("{name} ({}) - {status}", q.flag),
            or(&q.details(), "No hint available"),
            or(&q.url, "No url available"),
        ];
        lines.push(match self.flags.get(&q.flag) {
            Some(f) => {
                let at = f.completed.map_or_else(
                    || "never".into(),
                    |at| pyreal_rynth_oracle::time::date_time(at, self.offset),
                );
                format!(
                    "{}: {} CompletedOn:{at} Solves:{} MaxSolves:{} RepeatTime:{}",
                    f.key,
                    f.description,
                    f.solves,
                    f.max_solves,
                    pyreal_rynth_oracle::time::friendly(f.repeat)
                )
            }
            None => format!("{}: Never completed", q.flag),
        });
        if let Some(r) = self.book.reward(&q.flag) {
            lines.push(format!("Rewards: {}", r.long_summary()));
        }
        for l in lines {
            self.print(&l);
        }
    }

    /// Prints a list's entry: its name, flag and status, its notes and its page.
    pub fn print_entry(&mut self, name: &str, flag: &str, status: &str, says: &str, url: &str) {
        let mut head = name.to_owned();
        if !flag.is_empty() {
            head.push_str(&format!(" ({flag})"));
        }
        if !status.is_empty() {
            head.push_str(&format!(" - {status}"));
        }
        self.print(&head);
        for text in [says, url] {
            if !text.is_empty() {
                self.print(text);
            }
        }
    }

    pub fn print_legendary(&mut self, l: &trackers::Legendary) {
        let status = l.status(&self.flags, self.now);
        self.print_entry(&l.label(), &l.flags.join(", "), &status, &l.note, &l.url);
        self.print(trackers::LEGENDARY_NOTES_BY);
        if !l.video.is_empty() {
            self.print(&format!("Video: {}", l.video));
        }
    }

    pub fn print_marker(&mut self, m: &trackers::Marker) {
        let found = if m.is_found(&self.flags) { "found" } else { "" };
        let name = format!("Marker {}: {}", m.number, m.name);
        self.print_entry(&name, "", found, &m.hint, &m.url());
    }

    /// `/ro` with the words after it.
    pub fn command(&mut self, words: &str, state: &GameState) {
        let turn = |o: &mut Self, pane: Pane, name: &str, open: bool| {
            o.wants.push(if open {
                Want::Close(pane)
            } else {
                Want::Open(pane)
            });
            let now = if open { "hidden" } else { "shown" };
            o.print(&format!("{name} {now}."));
        };
        match Command::parse(words) {
            Command::Window => turn(self, Pane::Main, "Oracle window", self.shown.main),
            Command::Void => turn(self, Pane::Void, "Void window", self.shown.void),
            Command::Timers => turn(self, Pane::Timers, "Quest Timers window", self.shown.timers),
            Command::Quests => {
                let wait = self.flags.throttle_left(self.now_ms);
                let says = if !self.in_world {
                    "Log in first: the quest flags come from the server's /myquests.".into()
                } else if self.denied {
                    "This server has /myquests turned off, so quest flags can't be read.".into()
                } else if self.request() {
                    "Reading your quest flags (/myquests)...".into()
                } else if wait > 0 {
                    format!("The server answers one /myquests a minute; try again in {wait}s (the flags shown are kept).")
                } else {
                    "/myquests was sent moments ago; waiting for that reply.".into()
                };
                self.print(&says);
            }
            Command::Tab(tab) => {
                self.show_tab(tab);
                self.wants.push(Want::Open(Pane::Main));
                self.print(&format!("Oracle window shown on its {} tab.", tab.name()));
            }
            Command::About => {
                self.wants.push(Want::Settings(ABOUT_TAB));
                self.print("Based on Oracle of Dereth by Advis Eveldan - thank you! github.com/advis61/OracleOfDereth (MIT)");
            }
            Command::Guide(list) => {
                self.show_guide(list, None);
                self.wants.push(Want::Open(Pane::Main));
                self.print(&format!(
                    "Oracle window shown on its Guide tab: {}.",
                    list.name()
                ));
            }
            Command::Trackers(kind) => {
                self.quests_page.show_trackers(kind);
                self.show_tab(Tab::Quests);
                self.wants.push(Want::Open(Pane::Main));
                self.print(match kind {
                    Some(Kind::Legendary) => {
                        "Oracle window shown on the Quests tab: the Legendary Key quests."
                    }
                    Some(Kind::Marker) => {
                        "Oracle window shown on the Quests tab: the exploration markers."
                    }
                    _ => "Oracle window shown on the Quests tab: all trackers.",
                });
            }
            Command::Status => {
                let says = format!(
                    "Server: {}. {} quest flags read, {}, {} Void spells tracked, {} titles held.",
                    state.world.as_deref().unwrap_or("not known"),
                    self.flags.flags().len(),
                    self.counts(),
                    self.void.dots().len(),
                    state.titles.titles.len(),
                );
                self.print(&says);
            }
            Command::Help => self.print(USAGE),
            Command::Wiki(word) => {
                let says = match word {
                    WikiWord::On => self.set_wiki(true),
                    WikiWord::Off => self.set_wiki(false),
                    WikiWord::Read => self.read_wiki(),
                    WikiWord::Status => {
                        let mut says = format!("AC Community Wiki feed: {}", self.wiki_words());
                        if !self.settings.wiki_on {
                            says.push_str(&format!(" /ro wiki on reads {}", feed::WHAT_IT_READS));
                        }
                        says
                    }
                };
                self.print(&says);
            }
            Command::Unknown(word) => self.print(&format!("Unknown '/ro {word}'. {USAGE}")),
        }
    }

    /// How many quests the list has: "904 retail quests + 712 Aelrynth quests".
    pub fn counts(&self) -> String {
        let c = &self.catalog;
        match &c.pack {
            Some((name, _)) => format!(
                "{} retail quests + {} {name} quests",
                c.retail_count, c.server_count
            ),
            None => format!("{} retail quests", c.retail_count),
        }
    }

    /// The Guide tab on a list, and on one of its rows.
    pub fn show_guide(&mut self, list: GuideList, select: Option<String>) {
        self.guide_page.show(list, select);
        self.show_tab(Tab::Guide);
    }
}

/// Whether the character has trained skill `id`.
pub(super) fn knows(state: &GameState, id: u32) -> bool {
    state.skills.iter().any(|s| s.id == id && s.training >= 2)
}
