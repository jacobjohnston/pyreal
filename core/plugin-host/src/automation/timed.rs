//! RynthAi's Timed Commands (`TimedCommands/TimedCommands.cs`): chat commands sent every so many
//! seconds, in three lists as MagTools keeps them: this character, every character on this
//! server, and every character. A character runs all three.
//!
//! Files, in RynthAi's own format so a copy of its lists works here: `timed_commands.json` in the
//! character's folder (`<server>/Character/<name>/`), in the server's folder, and in the suite
//! folder.
//!
//! Each command: the text (sent as a script's line), every how many seconds (1 to 86400), the
//! first run how many seconds after login (0 is one interval), on or off, and only while the
//! macro runs. At most one command a second, none before login, in portal space or before its
//! first delay; one that came due while it couldn't run goes once when it can, then every
//! interval from then.

use std::path::{Path, PathBuf};

/// Which list a timed command is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimedScope {
    Character = 0,
    Server = 1,
    All = 2,
}

impl TimedScope {
    pub const ALL: [Self; 3] = [Self::Character, Self::Server, Self::All];

    /// Its name in a sentence.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Character => "this character",
            Self::Server => "this server",
            Self::All => "all characters",
        }
    }
}

/// One timed command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedCommand {
    pub command: String,
    /// Every how many seconds, 1 to 86400.
    pub seconds: u32,
    /// Seconds after login before the first run, 0 to 86400; 0 is one interval.
    pub first_after: u32,
    pub enabled: bool,
    /// Only while the macro runs.
    pub macro_only: bool,
    /// When it is due next, milliseconds; 0 is not scheduled yet. Not saved.
    pub next_due_ms: u64,
}

impl Default for TimedCommand {
    fn default() -> Self {
        Self {
            command: String::new(),
            seconds: Self::DEFAULT_SECONDS,
            first_after: 0,
            enabled: true,
            macro_only: false,
            next_due_ms: 0,
        }
    }
}

impl TimedCommand {
    pub const MIN_SECONDS: u32 = 1;
    pub const MAX_SECONDS: u32 = 86_400;
    pub const DEFAULT_SECONDS: u32 = 600;
    pub const MAX_LENGTH: usize = 200;

    /// An interval in whole seconds, 1 to 86400; not a number is the default 600.
    #[must_use]
    pub fn clamp_seconds(s: f64) -> u32 {
        if s.is_finite() {
            let n = s
                .round()
                .clamp(f64::from(Self::MIN_SECONDS), f64::from(Self::MAX_SECONDS));
            u32::try_from(pyreal_primitives::num::to_i64_f64(n)).unwrap_or(Self::DEFAULT_SECONDS)
        } else {
            Self::DEFAULT_SECONDS
        }
    }

    /// A first delay in whole seconds, 0 to 86400; negative or not a number is 0.
    #[must_use]
    pub fn clamp_first_after(s: f64) -> u32 {
        if s.is_finite() && s >= 0.0 {
            let n = s.round().min(f64::from(Self::MAX_SECONDS));
            u32::try_from(pyreal_primitives::num::to_i64_f64(n)).unwrap_or(0)
        } else {
            0
        }
    }

    /// One line, at most 200 characters.
    #[must_use]
    pub fn clean_command(text: &str) -> String {
        let t: String = text.replace(['\r', '\n'], " ").trim().to_owned();
        t.chars().take(Self::MAX_LENGTH).collect()
    }

    /// "every 30 s", "every 600 s (10 min)".
    #[must_use]
    pub fn every_text(&self) -> String {
        format!("every {}", duration(self.seconds))
    }
}

/// "30 s", "90 s (1 min 30 s)", "600 s (10 min)", "86400 s (24 h)".
#[must_use]
pub fn duration(seconds: u32) -> String {
    let s = format!("{seconds} s");
    if seconds < 60 {
        return s;
    }
    let (h, m, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h} h"));
    }
    if m > 0 {
        parts.push(format!("{m} min"));
    }
    if rest > 0 {
        parts.push(format!("{rest} s"));
    }
    format!("{s} ({})", parts.join(" "))
}

/// The file name of each list.
pub const FILE_NAME: &str = "timed_commands.json";
/// The format this version writes.
pub const FILE_VERSION: u32 = 2;

/// The three lists and their files.
#[derive(Debug, Default)]
pub struct TimedCommandSet {
    lists: [Vec<TimedCommand>; 3],
    paths: [Option<PathBuf>; 3],
    dirty: [bool; 3],
    loaded: bool,
    /// When a list last changed, milliseconds.
    pub changed_at_ms: u64,
}

impl TimedCommandSet {
    #[must_use]
    pub const fn loaded(&self) -> bool {
        self.loaded
    }

    #[must_use]
    pub fn list(&self, scope: TimedScope) -> &[TimedCommand] {
        &self.lists[scope as usize]
    }

    pub fn list_mut(&mut self, scope: TimedScope) -> &mut Vec<TimedCommand> {
        &mut self.lists[scope as usize]
    }

    /// Load the lists from the character's, the server's and the suite's files; a missing file is
    /// an empty list. What could not be read is in the answer.
    pub fn load(&mut self, character: &Path, server: &Path, suite: &Path) -> Vec<String> {
        let mut problems = Vec::new();
        self.paths = [
            Some(character.join(FILE_NAME)),
            Some(server.join(FILE_NAME)),
            Some(suite.join(FILE_NAME)),
        ];
        for scope in TimedScope::ALL {
            let i = scope as usize;
            self.lists[i].clear();
            self.dirty[i] = false;
            let Some(path) = &self.paths[i] else {
                continue;
            };
            let read = match std::fs::read_to_string(path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                r => r.map_err(|e| e.to_string()).and_then(|t| parse(&t)),
            };
            match read {
                Ok(list) => self.lists[i] = list,
                Err(e) => {
                    super::files::layout::keep_damaged(path);
                    problems.push(format!("{} ({}): {e}", scope.name(), path.display()));
                }
            }
        }
        self.loaded = true;
        problems
    }

    /// Forget the character at logout: nothing runs until the next load.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// A list was edited; [`Self::save_dirty`] writes it.
    pub fn mark_changed(&mut self, scope: TimedScope, now_ms: u64) {
        self.dirty[scope as usize] = true;
        self.changed_at_ms = now_ms;
    }

    #[must_use]
    pub fn any_dirty(&self) -> bool {
        self.dirty.iter().any(|d| *d)
    }

    /// Write every edited list, through a temporary file. What could not be written is in the
    /// answer.
    pub fn save_dirty(&mut self) -> Vec<String> {
        let mut problems = Vec::new();
        for scope in TimedScope::ALL {
            let i = scope as usize;
            if !self.dirty[i] {
                continue;
            }
            self.dirty[i] = false;
            let Some(path) = &self.paths[i] else {
                continue;
            };
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| {
                    let tmp = path.with_extension("json.tmp");
                    std::fs::write(&tmp, serialize(&self.lists[i]))?;
                    std::fs::rename(&tmp, path)
                });
            if let Err(e) = written {
                problems.push(format!("{} ({}): {e}", scope.name(), path.display()));
            }
        }
        problems
    }
}

/// A list as RynthAi writes it: `{"version":2,"commands":[{"command","seconds",
/// "firstAfterSeconds","enabled","macroOnly"}]}`.
#[must_use]
pub fn serialize(list: &[TimedCommand]) -> String {
    let commands: Vec<serde_json::Value> = list
        .iter()
        .map(|c| {
            serde_json::json!({
                "command": c.command,
                "seconds": c.seconds,
                "firstAfterSeconds": c.first_after,
                "enabled": c.enabled,
                "macroOnly": c.macro_only,
            })
        })
        .collect();
    let doc = serde_json::json!({ "version": FILE_VERSION, "commands": commands });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// A list from RynthAi's file. Version 1 kept `minutes` and `firstAfter` in minutes; they are read
/// as seconds.
///
/// # Errors
/// The text is not JSON.
pub fn parse(json: &str) -> Result<Vec<TimedCommand>, String> {
    let doc: serde_json::Value =
        serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let Some(commands) = doc.get("commands").and_then(serde_json::Value::as_array) else {
        return Ok(Vec::new());
    };
    let number = |e: &serde_json::Value, k: &str| e.get(k).and_then(serde_json::Value::as_f64);
    Ok(commands
        .iter()
        .filter(|e| e.is_object())
        .map(|e| TimedCommand {
            command: TimedCommand::clean_command(
                e.get("command")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
            ),
            seconds: TimedCommand::clamp_seconds(
                number(e, "seconds")
                    .or_else(|| number(e, "minutes").map(|m| m * 60.0))
                    .unwrap_or(f64::from(TimedCommand::DEFAULT_SECONDS)),
            ),
            first_after: TimedCommand::clamp_first_after(
                number(e, "firstAfterSeconds")
                    .or_else(|| number(e, "firstAfter").map(|m| m * 60.0))
                    .unwrap_or(0.0),
            ),
            enabled: e.get("enabled").and_then(serde_json::Value::as_bool) != Some(false),
            macro_only: e.get("macroOnly").and_then(serde_json::Value::as_bool) == Some(true),
            next_due_ms: 0,
        })
        .collect())
}

/// What the scheduler reads of the client this tick.
#[derive(Debug, Clone, Copy)]
pub struct TimedRunState {
    pub now_ms: u64,
    pub in_world: bool,
    pub portaling: bool,
    pub macro_running: bool,
}

/// When each timed command runs (see the module documentation).
#[derive(Debug, Default)]
pub struct TimedCommandScheduler {
    last_sent_ms: Option<u64>,
    login_ms: u64,
}

impl TimedCommandScheduler {
    /// Two timed commands are never sent less than this apart.
    pub const GAP_MS: u64 = 1000;

    /// Login completed at `now_ms`: every command starts its first delay from here.
    pub fn on_login(&mut self, set: &mut TimedCommandSet, now_ms: u64) {
        self.login_ms = now_ms;
        for scope in TimedScope::ALL {
            for i in 0..set.list(scope).len() {
                let c = &set.list(scope)[i];
                let due = if c.enabled && !c.command.is_empty() {
                    self.first_due(c, now_ms)
                } else {
                    0
                };
                set.list_mut(scope)[i].next_due_ms = due;
            }
        }
    }

    /// The first run of `c` after login, or after it was added or turned on when that is later.
    #[must_use]
    pub fn first_due(&self, c: &TimedCommand, from_ms: u64) -> u64 {
        let delay = if c.first_after > 0 {
            u64::from(c.first_after.min(TimedCommand::MAX_SECONDS)) * 1000
        } else {
            Self::interval_ms(c)
        };
        self.login_ms.max(from_ms) + delay
    }

    /// The interval in milliseconds, clamped so a half-typed box never means every tick.
    #[must_use]
    pub fn interval_ms(c: &TimedCommand) -> u64 {
        u64::from(TimedCommand::clamp_seconds(f64::from(c.seconds))) * 1000
    }

    /// The command to send now, if any: of those due, the one that has waited longest, at most one
    /// a call and [`Self::GAP_MS`] apart. A command seen for the first time is scheduled from now.
    pub fn try_next(
        &mut self,
        set: &mut TimedCommandSet,
        st: TimedRunState,
    ) -> Option<(String, TimedScope)> {
        if !set.loaded() {
            return None;
        }
        let mut pick: Option<(TimedScope, usize, u64)> = None;
        for scope in TimedScope::ALL {
            for i in 0..set.list(scope).len() {
                let c = &set.list(scope)[i];
                if !c.enabled || c.command.is_empty() {
                    set.list_mut(scope)[i].next_due_ms = 0;
                    continue;
                }
                if c.next_due_ms == 0 {
                    let due = self.first_due(c, st.now_ms);
                    set.list_mut(scope)[i].next_due_ms = due;
                }
                let c = &set.list(scope)[i];
                if st.now_ms >= c.next_due_ms
                    && (!c.macro_only || st.macro_running)
                    && pick.is_none_or(|(_, _, due)| c.next_due_ms < due)
                {
                    pick = Some((scope, i, c.next_due_ms));
                }
            }
        }
        let (scope, i, _) = pick?;
        let too_soon = self
            .last_sent_ms
            .is_some_and(|t| st.now_ms.saturating_sub(t) < Self::GAP_MS);
        if !st.in_world || st.portaling || too_soon {
            return None;
        }
        self.last_sent_ms = Some(st.now_ms);
        let c = &mut set.list_mut(scope)[i];
        c.next_due_ms = st.now_ms + Self::interval_ms(c);
        Some((c.command.clone(), scope))
    }

    /// A command sent by hand (Run now): its next run is one interval from now.
    pub fn ran_now(&mut self, c: &mut TimedCommand, now_ms: u64) {
        c.next_due_ms = now_ms + Self::interval_ms(c);
        self.last_sent_ms = Some(now_ms);
    }

    /// "in 4:30", "waits for the macro", "off", for the window and `/ra timed list`.
    #[must_use]
    pub fn next_text(c: &TimedCommand, now_ms: u64, macro_running: bool) -> String {
        if !c.enabled {
            return "off".into();
        }
        if c.command.is_empty() {
            return "no command".into();
        }
        if c.macro_only && !macro_running {
            return "waits for the macro".into();
        }
        if c.next_due_ms == 0 {
            return "scheduling".into();
        }
        let left = c.next_due_ms.saturating_sub(now_ms) / 1000;
        if left >= 3600 {
            format!("in {}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
        } else {
            format!("in {}:{:02}", left / 60, left % 60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(now_ms: u64) -> TimedRunState {
        TimedRunState {
            now_ms,
            in_world: true,
            portaling: false,
            macro_running: false,
        }
    }

    fn cmd(text: &str, seconds: u32) -> TimedCommand {
        TimedCommand {
            command: text.into(),
            seconds,
            ..TimedCommand::default()
        }
    }

    fn loaded(list: Vec<TimedCommand>) -> TimedCommandSet {
        let mut set = TimedCommandSet {
            loaded: true,
            ..TimedCommandSet::default()
        };
        *set.list_mut(TimedScope::Character) = list;
        set
    }

    #[test]
    fn a_list_that_does_not_read_is_kept_beside_the_file_written_over_it() {
        let dir = std::env::temp_dir().join(format!("pyreal-timed-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, "{\"version\":2,\"commands\":[{").unwrap();
        let mut set = TimedCommandSet::default();
        assert_eq!(set.load(&dir, &dir.join("a"), &dir.join("b")).len(), 1);
        set.list_mut(TimedScope::Character).push(cmd("/say hi", 30));
        set.mark_changed(TimedScope::Character, 0);
        assert!(set.save_dirty().is_empty());
        let kept = std::fs::read_to_string(dir.join(format!("{FILE_NAME}.damaged")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.unwrap_or_default(), "{\"version\":2,\"commands\":[{");
    }

    #[test]
    fn rynthais_files_read_back_and_version_one_minutes_become_seconds() {
        let list = vec![
            cmd("/say hi", 30),
            TimedCommand {
                first_after: 5,
                enabled: false,
                macro_only: true,
                ..cmd("/ra start", 600)
            },
        ];
        assert_eq!(parse(&serialize(&list)).unwrap(), list);
        let old = r#"{"version":1,"commands":[{"command":"/e waves","minutes":2,"firstAfter":1}]}"#;
        let read = parse(old).unwrap();
        assert_eq!((read[0].seconds, read[0].first_after), (120, 60));
        assert!(read[0].enabled && !read[0].macro_only);
        assert!(parse("not json").is_err());
        assert_eq!(TimedCommand::clamp_seconds(0.0), 1);
        assert_eq!(TimedCommand::clamp_seconds(f64::NAN), 600);
        assert_eq!(TimedCommand::clean_command("  a\r\nb  "), "a  b");
    }

    #[test]
    fn a_list_saved_with_a_byte_order_mark_reads() {
        let text =
            "\u{feff}{\"version\":2,\"commands\":[{\"command\":\"/say hi\",\"seconds\":30}]}";
        let list = parse(text).unwrap();
        assert_eq!((list[0].command.as_str(), list[0].seconds), ("/say hi", 30));
    }

    #[test]
    fn a_command_runs_after_its_first_interval_then_every_interval() {
        let mut set = loaded(vec![cmd("/say a", 30)]);
        let mut s = TimedCommandScheduler::default();
        s.on_login(&mut set, 1000);
        assert_eq!(s.try_next(&mut set, st(30_999)), None);
        assert_eq!(
            s.try_next(&mut set, st(31_000)),
            Some(("/say a".into(), TimedScope::Character))
        );
        assert_eq!(s.try_next(&mut set, st(60_000)), None);
        assert!(s.try_next(&mut set, st(61_000)).is_some());
    }

    #[test]
    fn one_a_second_the_longest_waiting_first_and_none_in_portal_space() {
        let mut set = loaded(vec![cmd("/say a", 10), cmd("/say b", 5)]);
        let mut s = TimedCommandScheduler::default();
        s.on_login(&mut set, 0);
        let mut portal = st(20_000);
        portal.portaling = true;
        assert_eq!(s.try_next(&mut set, portal), None);
        // Both due: b has waited longest; a one second later, not before.
        assert_eq!(s.try_next(&mut set, st(20_000)).unwrap().0, "/say b");
        assert_eq!(s.try_next(&mut set, st(20_500)), None);
        assert_eq!(s.try_next(&mut set, st(21_000)).unwrap().0, "/say a");
    }

    #[test]
    fn macro_only_waits_for_the_macro_and_the_first_delay_counts_from_login() {
        let mut set = loaded(vec![TimedCommand {
            macro_only: true,
            first_after: 2,
            ..cmd("/say m", 60)
        }]);
        let mut s = TimedCommandScheduler::default();
        s.on_login(&mut set, 0);
        assert_eq!(s.try_next(&mut set, st(5_000)), None, "the macro is off");
        assert_eq!(
            TimedCommandScheduler::next_text(&set.list(TimedScope::Character)[0], 5_000, false),
            "waits for the macro"
        );
        let mut on = st(5_000);
        on.macro_running = true;
        assert!(s.try_next(&mut set, on).is_some());
        assert_eq!(
            TimedCommandScheduler::next_text(&set.list(TimedScope::Character)[0], 5_000, true),
            "in 1:00"
        );
    }

    #[test]
    fn the_lists_are_kept_in_their_three_files() {
        let dir = std::env::temp_dir().join(format!("pyreal-timed-{}", std::process::id()));
        let (character, server) = (dir.join("Srv/Character/Ethangar"), dir.join("Srv"));
        let mut set = TimedCommandSet::default();
        assert!(set.load(&character, &server, &dir).is_empty());
        set.list_mut(TimedScope::Server).push(cmd("/say s", 90));
        set.mark_changed(TimedScope::Server, 1);
        assert!(set.save_dirty().is_empty());
        assert!(server.join(FILE_NAME).exists());
        assert!(
            !character.join(FILE_NAME).exists(),
            "an unedited list is not written"
        );
        let mut again = TimedCommandSet::default();
        assert!(again.load(&character, &server, &dir).is_empty());
        assert_eq!(again.list(TimedScope::Server)[0].command, "/say s");
        assert_eq!(duration(90), "90 s (1 min 30 s)");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// RynthAi's `/ra timed` usage.
pub const USAGE: &str = "Usage: /ra timed [server|all] list | add <seconds> <command> | remove <n> | on <n> | off <n> | run <n>.";

/// Whether `/ra timed` with `args` only reads.
#[must_use]
pub fn word_only_reads(args: &[String]) -> bool {
    let rest: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();
    let verb = rest.iter().find(|a| {
        !matches!(
            a.as_str(),
            "server" | "all" | "global" | "char" | "character" | "me"
        )
    });
    verb.is_none_or(|v| v == "list" || v == "ls")
}

impl super::Native {
    /// `/ra timed ...`, as RynthAi answers it: the list word (`server` or `all`, none for this
    /// character) comes first, then the verb.
    ///
    /// # Errors
    /// A verb or a number it doesn't take, or no list loaded yet.
    pub fn timed_word(&mut self, args: &[String]) -> Result<String, String> {
        let mut at = 0;
        let mut scope = TimedScope::Character;
        match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
            Some("server") => {
                scope = TimedScope::Server;
                at = 1;
            }
            Some("all" | "global") => {
                scope = TimedScope::All;
                at = 1;
            }
            Some("char" | "character" | "me") => at = 1,
            _ => {}
        }
        let word = match scope {
            TimedScope::Character => "",
            TimedScope::Server => " server",
            TimedScope::All => " all",
        };
        let verb = args
            .get(at)
            .map_or_else(|| "list".to_owned(), |v| v.to_ascii_lowercase());
        let name = scope.name();
        if !self.timed.loaded() {
            return Err("Timed commands load once you are in the world.".into());
        }
        let now = self.timed_now_ms;
        let running = matches!(self.engine.phase(), pyreal_automation::Phase::Running);
        match verb.as_str() {
            "list" | "ls" => {
                let list = self.timed.list(scope);
                if list.is_empty() {
                    return Ok(format!(
                        "No timed commands for {name}. /ra timed{word} add <seconds> <command> adds one."
                    ));
                }
                for (i, c) in list.iter().enumerate() {
                    let text = if c.command.is_empty() {
                        "(empty)"
                    } else {
                        c.command.as_str()
                    };
                    let only = if c.macro_only {
                        ", only while the macro runs"
                    } else {
                        ""
                    };
                    self.world.told.push(format!(
                        "{}. {text}, {}{only}, {}.",
                        i + 1,
                        c.every_text(),
                        TimedCommandScheduler::next_text(c, now, running)
                    ));
                }
                Ok(format!("Timed commands for {name} ({}):", list.len()))
            }
            "add" => {
                let usage = || {
                    format!(
                        "Usage: /ra timed{word} add <seconds from 1 to 86400> <command>. 600 is every 10 minutes."
                    )
                };
                let seconds = args
                    .get(at + 1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .filter(|s| (TimedCommand::MIN_SECONDS..=TimedCommand::MAX_SECONDS).contains(s))
                    .ok_or_else(usage)?;
                let text =
                    TimedCommand::clean_command(&args.get(at + 2..).unwrap_or_default().join(" "));
                if text.is_empty() {
                    return Err(usage());
                }
                let c = TimedCommand {
                    command: text.clone(),
                    seconds,
                    ..TimedCommand::default()
                };
                let every = c.every_text();
                self.timed.list_mut(scope).push(c);
                let n = self.timed.list(scope).len();
                self.timed.mark_changed(scope, now);
                self.save_timed();
                Ok(format!(
                    "Timed command {n} for {name}: {text}, {every}, the first in {}.",
                    duration(seconds)
                ))
            }
            "remove" | "rm" | "delete" | "on" | "off" | "run" => {
                let n = args
                    .get(at + 1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| {
                        format!("Usage: /ra timed{word} {verb} <n>, the number in /ra timed{word} list.")
                    })?;
                if n > self.timed.list(scope).len() {
                    return Err(format!(
                        "There is no timed command {n} for {name}. /ra timed{word} list shows them."
                    ));
                }
                let text = self.timed.list(scope)[n - 1].command.clone();
                match verb.as_str() {
                    "run" => {
                        if text.is_empty() {
                            return Err(format!(
                                "Timed command {n} for {name} has no command to run."
                            ));
                        }
                        let c = &mut self.timed.list_mut(scope)[n - 1];
                        self.timed_run.ran_now(c, now);
                        self.send_timed(&text, scope);
                        return Ok(format!("Ran timed command {n} for {name}: {text}"));
                    }
                    "on" => {
                        let c = &mut self.timed.list_mut(scope)[n - 1];
                        c.enabled = true;
                        c.next_due_ms = 0;
                    }
                    "off" => self.timed.list_mut(scope)[n - 1].enabled = false,
                    _ => {
                        self.timed.list_mut(scope).remove(n - 1);
                    }
                }
                self.timed.mark_changed(scope, now);
                self.save_timed();
                Ok(match verb.as_str() {
                    "on" => format!("Timed command {n} for {name} is on: {text}"),
                    "off" => format!("Timed command {n} for {name} is off: {text}"),
                    _ => format!("Removed timed command {n} for {name}: {text}"),
                })
            }
            // The window's own edits, which RynthAi's window makes in the list itself.
            "blank" => {
                self.timed.list_mut(scope).push(TimedCommand::default());
                self.timed.mark_changed(scope, now);
                Ok(String::new())
            }
            "set" => {
                let n = args
                    .get(at + 1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|n| (1..=self.timed.list(scope).len()).contains(n))
                    .ok_or_else(|| format!("There is no such timed command for {name}."))?;
                let field = args
                    .get(at + 2)
                    .map(|f| f.to_ascii_lowercase())
                    .unwrap_or_default();
                let value = args.get(at + 3..).unwrap_or_default().join(" ");
                let number = || value.trim().parse::<f64>().unwrap_or(f64::NAN);
                let c = &mut self.timed.list_mut(scope)[n - 1];
                match field.as_str() {
                    "command" => c.command = TimedCommand::clean_command(&value),
                    // As it is typed: its next run keeps its time.
                    "seconds" => c.seconds = TimedCommand::clamp_seconds(number()),
                    // The box was left: the interval starts again.
                    "every" => {
                        c.seconds = TimedCommand::clamp_seconds(number());
                        c.next_due_ms = 0;
                    }
                    "first" => c.first_after = TimedCommand::clamp_first_after(number()),
                    "macro" => c.macro_only = value.eq_ignore_ascii_case("on"),
                    _ => return Err(format!("A timed command has no {field} to set.")),
                }
                self.timed.mark_changed(scope, now);
                Ok(String::new())
            }
            _ => Err(USAGE.into()),
        }
    }

    /// Each list's commands as the window shows them, with when each runs next.
    #[must_use]
    pub fn timed_rows(&self) -> [Vec<TimedRowFacts>; 3] {
        let running = matches!(self.engine.phase(), pyreal_automation::Phase::Running);
        TimedScope::ALL.map(|scope| {
            self.timed
                .list(scope)
                .iter()
                .map(|c| TimedRowFacts {
                    command: c.command.clone(),
                    seconds: c.seconds,
                    first_after: c.first_after,
                    enabled: c.enabled,
                    macro_only: c.macro_only,
                    next: TimedCommandScheduler::next_text(c, self.timed_now_ms, running),
                })
                .collect()
        })
    }
}

/// One command as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedRowFacts {
    pub command: String,
    pub seconds: u32,
    pub first_after: u32,
    pub enabled: bool,
    pub macro_only: bool,
    /// When it runs next, in words ("in 4:30", "off").
    pub next: String,
}

#[cfg(test)]
mod word_tests {
    use super::{TimedScope, FILE_NAME};
    use crate::automation::Native;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    /// "600" typed over "30" passes through "6", which must not send the command in 6 seconds.
    #[test]
    fn an_interval_being_typed_keeps_the_next_run_until_the_box_is_left() {
        use super::{TimedCommandScheduler, TimedRunState};
        let dir = std::env::temp_dir().join(format!("pyreal-timed-typed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut n = Native::open(Some(&dir), "Thistledown", "Ethangar");
        let _ = n.timed.load(&dir.join("c"), &dir.join("s"), &dir.join("a"));
        n.timed_word(&words("add 300 /say hi")).unwrap();
        let mut run = TimedCommandScheduler::default();
        let mut tick = |n: &mut Native, now_ms: u64| {
            let st = TimedRunState {
                now_ms,
                in_world: true,
                portaling: false,
                macro_running: true,
            };
            run.try_next(&mut n.timed, st).is_some()
        };
        assert!(!tick(&mut n, 1_000));
        n.timed_word(&words("set 1 seconds 6")).unwrap();
        assert!(!(2..20).any(|s| tick(&mut n, s * 1_000)));
        n.timed_word(&words("set 1 seconds 600")).unwrap();
        n.timed_word(&words("set 1 every 600")).unwrap();
        assert!(!tick(&mut n, 20_000));
        assert!(!tick(&mut n, 619_000));
        assert!(tick(&mut n, 620_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ra_timed_adds_lists_turns_off_runs_and_removes_as_rynthai_does() {
        let dir = std::env::temp_dir().join(format!("pyreal-timed-word-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut n = Native::open(Some(&dir), "Thistledown", "Ethangar");
        assert!(
            n.timed_word(&words("list")).is_err(),
            "not loaded before the world"
        );
        let f = n.files.clone().expect("files");
        let character = f
            .character_dir()
            .join(crate::automation::files::layout::safe_name(&f.character));
        assert!(n
            .timed
            .load(&character, &f.server_dir(), &f.root)
            .is_empty());
        n.timed_run.on_login(&mut n.timed, 0);
        assert_eq!(
            n.timed_word(&words("list")).unwrap(),
            "No timed commands for this character. /ra timed add <seconds> <command> adds one."
        );
        assert_eq!(
            n.timed_word(&words("add 30 /say hello there")).unwrap(),
            "Timed command 1 for this character: /say hello there, every 30 s, the first in 30 s."
        );
        assert!(character.join(FILE_NAME).exists(), "kept at once");
        assert_eq!(
            n.timed_word(&words("list")).unwrap(),
            "Timed commands for this character (1):"
        );
        assert_eq!(
            n.world.told.last().map(String::as_str),
            Some("1. /say hello there, every 30 s, scheduling."),
            "as RynthAi: the next tick gives it its time"
        );
        assert!(n
            .timed_word(&words("off 1"))
            .unwrap()
            .ends_with("is off: /say hello there"));
        assert!(!n.timed.list(TimedScope::Character)[0].enabled);
        assert!(n
            .timed_word(&words("run 1"))
            .unwrap()
            .starts_with("Ran timed command 1"));
        assert!(n.timed_word(&words("server add 600 /e waves")).is_ok());
        assert_eq!(n.timed.list(TimedScope::Server).len(), 1);
        assert!(f.server_dir().join(FILE_NAME).exists());
        assert!(n
            .timed_word(&words("remove 1"))
            .unwrap()
            .starts_with("Removed timed command 1"));
        assert!(n.timed.list(TimedScope::Character).is_empty());
        assert!(n.timed_word(&words("add 0 /say no")).is_err());
        assert!(n.timed_word(&words("remove 5")).is_err());
        assert!(n.timed_word(&words("dance")).is_err());
        // The window's own edits.
        assert!(n.timed_word(&words("blank")).is_ok());
        assert!(n
            .timed_word(&words("set 1 command /say from the window"))
            .is_ok());
        assert!(n.timed_word(&words("set 1 seconds 0")).is_ok());
        assert!(n.timed_word(&words("set 1 first 45")).is_ok());
        assert!(n.timed_word(&words("set 1 macro on")).is_ok());
        let row = &n.timed_rows()[0][0];
        assert_eq!(
            (
                row.command.as_str(),
                row.seconds,
                row.first_after,
                row.macro_only
            ),
            ("/say from the window", 1, 45, true)
        );
        assert!(n.timed_word(&words("set 9 seconds 5")).is_err());
        assert!(n.timed_word(&words("set 1 colour red")).is_err());
        assert!(super::word_only_reads(&words("server list")));
        assert!(!super::word_only_reads(&words("all add 5 /say x")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
