//! AutoTrade, ported from UtilityBelt's (MIT licensed, see `docs/plugins/THIRD-PARTY.md`) as
//! RynthAi has it. When a trade opens with AutoTrade on, or on `/ub autotrade`, the items a Keep
//! or `Keep #` rule of `<partner>.utl` or `default.utl` matches go into the trade window, and with
//! Auto Accept After Adding on the trade is then accepted, if the profile was the partner's own
//! or the partner is on an auto-accept list. Apart from that, the accept of a
//! partner whose name is on an auto-accept list is answered with ours. All of it is off until the
//! player turns it on.
//!
//! The rules are in `rules`, a run's steps in `session`; this is the client's share: the settings
//! and files, the pack as the rules see it, the commands, and the actions sent.

mod rules;
pub(super) mod seen;
mod session;
#[cfg(test)]
mod tests;

use crate::trace::cat_log;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pyreal_automation::inventory::keep_key;
use pyreal_automation::{
    Activity, After, Answer, Budget, Command, Phase, Priority, Step, View, Want, WeaponChoice,
};
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::platform::files as disk;
use pyreal_plugin_api::{AutoDomain, BotFeature, DomainRule, LogCat, Value};
use pyreal_primitives::ObjectId;

use super::auto_vendor::FOCUS;
use super::files::layout::{safe_name, AUTO_TRADE};
use super::{items, Native, NATIVE};
use crate::loot::{LootAction, Profile};

pub use rules::name_pattern;
use rules::{Facts, Say};
use seen::TradeSeen;
use session::{Acceptor, Item, Options, Out, Reply, Session};

/// The character file's table.
const SECTION: &str = "auto_trade";
/// The file of a folder's auto-accept names, as UtilityBelt keeps them.
const ACCEPT_LIST: &str = "autoAcceptList.json";
/// Int property 114, `Attuned`.
const ATTUNED: u32 = 114;
/// Int property 33, `Bonded`.
const BONDED: u32 = 33;

const USAGE: &str = "Usage: /ub autotrade [<lootProfile>.utl | autoaccept {add[g|s] <namePattern> | \
                     remove[g|s] <namePattern> | list}], or /ra autotrade on | off | status | stop.";

/// RynthAi's Give Interval when the file names none, in milliseconds.
pub const GIVE_INTERVAL_MS: u32 = 150;

/// AutoTrade's settings, all off or empty until the player says otherwise, and the Give Interval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeSettings {
    /// Run when a trade window opens.
    pub enabled: bool,
    /// Only say what would be added.
    pub test_mode: bool,
    /// Say it is finished by a tell to oneself, for a meta to wait on.
    pub think: bool,
    pub only_main_pack: bool,
    /// Accept once every item added shows in the window.
    pub auto_accept: bool,
    /// Whose accept is answered: name patterns, each for a whole name.
    pub accept_from: Vec<String>,
    /// The least time between two gives of RynthSuite's, in milliseconds.
    pub give_interval_ms: u32,
}

impl Default for TradeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            test_mode: false,
            think: false,
            only_main_pack: false,
            auto_accept: false,
            accept_from: Vec::new(),
            give_interval_ms: GIVE_INTERVAL_MS,
        }
    }
}

type Flag = fn(&mut TradeSettings) -> &mut bool;

/// Each yes-or-no setting: its key in the file and its name for `/ub opt set AutoTrade.<name>`.
const FLAGS: [(&str, &str, Flag); 5] = [
    ("enabled", "Enabled", |s| &mut s.enabled),
    ("test_mode", "TestMode", |s| &mut s.test_mode),
    ("think", "Think", |s| &mut s.think),
    ("only_main_pack", "OnlyFromMainPack", |s| {
        &mut s.only_main_pack
    }),
    ("auto_accept", "AutoAccept", |s| &mut s.auto_accept),
];

impl TradeSettings {
    fn from_table(t: &toml::Table) -> Self {
        let mut s = Self::default();
        for (key, _, flag) in FLAGS {
            *flag(&mut s) = t.get(key).and_then(toml::Value::as_bool).unwrap_or(false);
        }
        s.accept_from = t
            .get("accept_from")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        if let Some(ms) = t
            .get("give_interval_ms")
            .and_then(toml::Value::as_integer)
            .and_then(|n| u32::try_from(n).ok())
        {
            s.give_interval_ms = ms;
        }
        s
    }

    fn to_table(&self) -> toml::Table {
        let mut s = self.clone();
        let mut t = toml::Table::new();
        for (key, _, flag) in FLAGS {
            if *flag(&mut s) {
                t.insert(key.into(), true.into());
            }
        }
        if !s.accept_from.is_empty() {
            t.insert("accept_from".into(), s.accept_from.into());
        }
        if s.give_interval_ms != GIVE_INTERVAL_MS {
            t.insert(
                "give_interval_ms".into(),
                i64::from(s.give_interval_ms).into(),
            );
        }
        t
    }

    fn options(&self) -> Options {
        Options {
            test_mode: self.test_mode,
            only_main_pack: self.only_main_pack,
            auto_accept: self.auto_accept,
            trusted: false,
        }
    }
}

/// Whether `name` is one of AutoTrade's options (`AutoTrade.<name>`, any case).
#[must_use]
pub fn is_option(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("autotrade.")
}

/// Whether the command `args` only reads.
#[must_use]
pub fn only_reads(args: &str) -> bool {
    let words: Vec<String> = args
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(
        words.as_slice(),
        ["status" | "help"] | ["autoaccept", "list"] | ["opt", "get", ..]
    )
}

/// One run with its profile, and what the profile said of each item.
#[derive(Debug)]
struct Run {
    session: Session,
    profile: Profile,
    judged: Judged,
    /// AutoTrade may accept this one by itself.
    trusted: bool,
}

/// The profile's word on each item, kept until the item changes.
type Judged = BTreeMap<u32, ((u32, u32, u64), Say)>;

/// AutoTrade's share of the client's automation.
#[derive(Debug, Default)]
pub(super) struct AutoTrade {
    settings: TradeSettings,
    run: Option<Run>,
    acceptor: Acceptor,
    /// The partner at the last frame; none before the first.
    partner: Option<Option<u32>>,
    /// The trade window at the last frame.
    seen: TradeSeen,
    completed: u32,
    /// The host's id of the run's action out.
    waiting: Option<i64>,
    /// A run is under way: the rest of automation waits.
    busy: Arc<AtomicBool>,
    /// When the player last pressed a key, clicked or typed a command (frame time).
    input_at: Option<f64>,
    now: f64,
    /// The partners of runs ended since the last frame, to be said.
    finished: Vec<String>,
}

impl AutoTrade {
    pub(super) fn new(doc: &super::files::layout::Doc) -> Self {
        Self {
            settings: TradeSettings::from_table(&doc.section(SECTION)),
            ..Self::default()
        }
    }

    /// The activity that holds the rest of automation while a run is under way.
    pub(super) fn holder(&self) -> Box<dyn Activity<Command>> {
        Box::new(Holder(Arc::clone(&self.busy)))
    }

    pub(super) const fn give_interval_ms(&self) -> u32 {
        self.settings.give_interval_ms
    }

    pub(super) fn note_input(&mut self, now: f64) {
        self.input_at = Some(now);
    }

    fn end(&mut self) -> bool {
        let Some(run) = self.run.take() else {
            return false;
        };
        self.waiting = None;
        self.busy.store(false, Ordering::Relaxed);
        self.finished.push(run.session.partner_name);
        true
    }
}

/// Walking, looting and fighting wait while the trade window is being filled. Safety, heals and
/// buffs go first. RynthAi runs BuffManager ahead of AutoTrade's hold and no combat, looting or
/// navigation while it trades, a monster close or not.
struct Holder(Arc<AtomicBool>);

impl Activity<Command> for Holder {
    fn log_cat(&self) -> LogCat {
        LogCat::Trade
    }

    fn id(&self) -> &str {
        "auto-trade"
    }

    fn name(&self) -> &str {
        "AutoTrade"
    }

    // Raised to buffs from the fight's place, so Auto-Buff goes first and combat waits.
    fn priority(&self) -> Priority {
        Priority::Buffs
    }

    fn class(&self) -> Priority {
        Priority::Combat
    }

    fn feature(&self) -> Option<BotFeature> {
        None
    }

    fn want(&mut self, _view: &View<'_>) -> Option<Want> {
        self.0
            .load(Ordering::Relaxed)
            .then(|| Want::because("AutoTrade is filling the trade window."))
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<Command> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }
}

/// A trade partner's name as a file's: what no file name may hold is an underscore.
fn file_of(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The first of `dirs` holding `name`, else the first holding `default.utl`; else the path in the
/// last folder that was looked for.
fn find_profile(dirs: &[PathBuf], name: &str) -> Result<PathBuf, PathBuf> {
    [name, "default.utl"]
        .iter()
        .flat_map(|n| dirs.iter().map(move |d| d.join(n)))
        .find(|p| disk::exists(p))
        .ok_or_else(|| dirs.last().map_or_else(PathBuf::new, |d| d.join(name)))
}

/// Whether AutoTrade may accept by itself: the profile is the partner's own, or the partner is on
/// an auto-accept list. `default.utl` serves anyone who opens a trade, so it earns no accept.
fn trusted(profile: &Path, partner: &str, patterns: &[String]) -> bool {
    let own = format!("{}.utl", file_of(partner));
    let theirs = !own.eq_ignore_ascii_case("default.utl")
        && profile
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(&own));
    theirs || rules::listed(partner, patterns).is_some()
}

/// The names in a folder's auto-accept file; none when there is no file.
fn read_names(path: &Path) -> Result<Vec<String>, String> {
    if !disk::exists(path) {
        return Ok(Vec::new());
    }
    let text = disk::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

fn write_names(path: &Path, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        if disk::exists(path) {
            disk::remove_file(path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        disk::make_dirs(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(names).map_err(|e| e.to_string())?;
    disk::write(path, text).map_err(|e| e.to_string())
}

/// What `profile` says of `item`: a Keep rule gives it only when it is certainly the rule that
/// decides it.
fn judge(
    profile: &Profile,
    world: &pyreal_client_model::World,
    ch: &crate::loot::Character,
    item: ObjectId,
) -> Say {
    let sale = profile.sale(world, ch, item);
    let Some((keeps, _)) = sale.kept_by else {
        return Say::No;
    };
    match profile.classify(world, ch, item) {
        Some(rule) if sale.certain => {
            let up_to = match rule.action {
                LootAction::Keep => None,
                LootAction::KeepUpTo(n) => Some(n),
                _ => return Say::No,
            };
            let at = profile.rules.iter().position(|r| std::ptr::eq(r, rule));
            Say::Give {
                rule: rule.name.clone(),
                key: keep_key(&rule.name, at.unwrap_or_default()),
                up_to,
            }
        }
        _ => Say::Unsure(keeps.name.clone()),
    }
}

impl Native {
    /// AutoTrade's settings as they are.
    #[must_use]
    pub fn trade_settings(&self) -> TradeSettings {
        self.autotrade.settings.clone()
    }

    /// Put AutoTrade's settings in force and into `[auto_trade]`.
    ///
    /// # Errors
    /// The character's file could not be written.
    pub fn set_trade_settings(&mut self, s: TradeSettings) -> Result<(), String> {
        // Turned off, a run under way stops.
        if self.autotrade.settings.enabled && !s.enabled {
            self.autotrade.end();
        }
        self.doc.set_section(SECTION, s.to_table());
        self.autotrade.settings = s;
        self.keep_settings("AutoTrade")
    }

    /// Stop a run under way: Stop All or Panic.
    pub(super) fn stop_trading(&mut self) {
        self.autotrade.end();
        self.autotrade.acceptor = Acceptor::default();
    }

    /// Why AutoTrade does nothing now, if it does nothing.
    fn trade_refusal(&self) -> Option<String> {
        if !self.engine.is_allowed() {
            return Some(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        if matches!(self.engine.phase(), Phase::Paused { .. }) {
            return Some("automation is paused.".to_owned());
        }
        let policy = &self.world.policy;
        if self.world.obs.player_killer && !policy.pk_automation {
            return Some("this server blocks automation while you are PK.".to_owned());
        }
        let attended = self
            .autotrade
            .input_at
            .is_some_and(|t| self.autotrade.now - t < policy.bots.attended_for().as_secs_f64());
        match policy.rule(AutoDomain::Trade) {
            DomainRule::Allow => None,
            DomainRule::InteractiveOnly if attended => None,
            DomainRule::InteractiveOnly => {
                Some("this server requires attended play for automated trades.".to_owned())
            }
            DomainRule::Deny => Some("this server blocks automated player trades.".to_owned()),
        }
    }

    /// Whether the trade is with the shop whose window is open: that purchase is the player's.
    fn buying_from(&self, partner_name: &str) -> bool {
        self.browsing
            .as_ref()
            .is_some_and(|b| b.browse.shop.eq_ignore_ascii_case(partner_name.trim()))
    }

    /// The folders profiles and auto-accept lists are looked for in: this character's, this
    /// server's, and the one every server shares.
    fn trade_dirs(&self) -> Option<[PathBuf; 3]> {
        let f = self.files.as_ref()?;
        Some([
            f.trade_dir().join(safe_name(&f.character)),
            f.trade_dir(),
            f.root.join(AUTO_TRADE),
        ])
    }

    /// Every auto-accept name pattern in force: the settings' and the three folders' files'.
    fn accept_patterns(&self) -> Vec<String> {
        let mut out = self.autotrade.settings.accept_from.clone();
        for dir in self.trade_dirs().iter().flatten() {
            let path = dir.join(ACCEPT_LIST);
            match read_names(&path) {
                Ok(names) => out.extend(names),
                Err(why) => cat_log!(
                    warn,
                    "automation",
                    LogCat::Trade,
                    "{} could not be read: {why}",
                    path.display()
                ),
            }
        }
        out.retain(|p| !p.trim().is_empty());
        let mut seen = BTreeSet::new();
        out.retain(|p| seen.insert(p.clone()));
        out
    }

    /// Start a run over the open trade, with the profile named or the partner's.
    fn start_trading(&mut self, named: Option<&str>) -> Result<String, String> {
        let no = |why: &str| Err(format!("AutoTrade: {why}"));
        if let Some(why) = self.trade_refusal() {
            return no(&why);
        }
        if self.autotrade.run.is_some() {
            return no("already running.");
        }
        let seen = self.autotrade.seen.clone();
        let Some(session) = Session::new(&seen, self.autotrade.now) else {
            return no("you must open a trade with someone first!");
        };
        if self.buying_from(&seen.partner_name) {
            return no("you are buying from that shop, so AutoTrade stands aside.");
        }
        let Some(dirs) = self.trade_dirs() else {
            return no("cannot load a profile without a settings folder.");
        };
        // The character's folder is made, so the player can see where profiles go.
        if let Err(e) = disk::make_dirs(&dirs[0]) {
            cat_log!(
                warn,
                "automation",
                LogCat::Trade,
                "{} could not be made: {e}",
                dirs[0].display()
            );
        }
        // A name is a file's name in one of the folders, never a path to elsewhere.
        let name = match named {
            Some(n) => file_of(n.trim().trim_matches('"')),
            None => format!("{}.utl", file_of(&seen.partner_name)),
        };
        let path = match find_profile(&dirs, &name) {
            Ok(p) => p,
            Err(p) => return Err(format!("No auto trade profile exists: {}", p.display())),
        };
        let profile = disk::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| Profile::read(&super::loot_edit::decode(&b).0).map_err(|e| e.to_string()))
            .map_err(|why| {
                format!(
                    "AutoTrade: unable to load loot profile {}: {why}",
                    path.display()
                )
            })?;
        let said = format!(
            "AutoTrade: trading with {} using {} ({} rules){}",
            seen.partner_name,
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            profile.rules.len(),
            if self.autotrade.settings.test_mode {
                " [test mode]"
            } else {
                ""
            }
        );
        let trusted = trusted(&path, &seen.partner_name, &self.accept_patterns());
        self.autotrade.run = Some(Run {
            session,
            profile,
            judged: Judged::new(),
            trusted,
        });
        self.autotrade.busy.store(true, Ordering::Relaxed);
        Ok(said)
    }

    /// `/ub autotrade <args>` (and `/ra autotrade`, `/ub opt set AutoTrade.*` as `opt ...`).
    /// `typed`: the player typed it, rather than a meta or a route.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn trade_command(&mut self, args: &str, typed: bool) -> Result<String, String> {
        if typed {
            self.autotrade.input_at = Some(self.autotrade.now);
        }
        let args = args.trim();
        match args.to_ascii_lowercase().as_str() {
            "" => return self.start_trading(None),
            "on" | "enable" => return self.trade_flag("enabled", true, typed),
            "off" | "disable" => return self.trade_flag("enabled", false, typed),
            "stop" | "cancel" | "quit" => {
                return Ok(if self.autotrade.end() {
                    "AutoTrade: stopped.".to_owned()
                } else {
                    "AutoTrade: not running.".to_owned()
                });
            }
            "status" => return Ok(self.trade_status()),
            "help" => return Ok(USAGE.to_owned()),
            _ => {}
        }
        let mut words = args.split_whitespace();
        let first = words.next().unwrap_or_default().to_ascii_lowercase();
        match first.as_str() {
            "autoaccept" => {
                let verb = words.next().unwrap_or_default().to_ascii_lowercase();
                let pattern = words.collect::<Vec<_>>().join(" ");
                self.trade_accept_list(&verb, &pattern, typed)
            }
            "opt" => {
                let set = words.next().unwrap_or_default().eq_ignore_ascii_case("set");
                let name = words.next().unwrap_or_default();
                let value = words.collect::<Vec<_>>().join(" ");
                self.trade_option(set, name, &value, typed)
            }
            _ if args.to_ascii_lowercase().ends_with(".utl") => self.start_trading(Some(args)),
            _ => Err(USAGE.to_owned()),
        }
    }

    /// Set one yes-or-no setting.
    fn trade_flag(&mut self, key: &str, on: bool, typed: bool) -> Result<String, String> {
        // Who gets the player's items accepted for them is the player's own to widen.
        if key == "auto_accept" && on && !typed {
            return Err(
                "AutoTrade: a meta or a route can't turn auto accept on. Type it yourself, or \
                 use RynthSuite Settings."
                    .to_owned(),
            );
        }
        let mut s = self.autotrade.settings.clone();
        let Some((_, name, flag)) = FLAGS.into_iter().find(|f| f.0 == key) else {
            return Err(USAGE.to_owned());
        };
        *flag(&mut s) = on;
        self.set_trade_settings(s)?;
        Ok(match key {
            "enabled" if on => "AutoTrade: enabled. It runs when a trade window opens.".to_owned(),
            "enabled" => "AutoTrade: disabled.".to_owned(),
            _ => format!("AutoTrade.{name} is {on}."),
        })
    }

    fn trade_option(
        &mut self,
        set: bool,
        name: &str,
        value: &str,
        typed: bool,
    ) -> Result<String, String> {
        let own = name.get("autotrade.".len()..).unwrap_or_default();
        let Some((key, shown, flag)) = FLAGS.into_iter().find(|f| f.1.eq_ignore_ascii_case(own))
        else {
            return Err(format!(
                "{name} is not an option. AutoTrade has Enabled, TestMode, Think, \
                 OnlyFromMainPack and AutoAccept."
            ));
        };
        if !set {
            let mut s = self.autotrade.settings.clone();
            return Ok(format!("AutoTrade.{shown} is {}.", *flag(&mut s)));
        }
        let on = match value.trim().to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => true,
            "false" | "off" | "no" | "0" => false,
            _ => return Err(format!("AutoTrade.{shown} is set to true or false.")),
        };
        self.trade_flag(key, on, typed)
    }

    /// `autoaccept add|remove[g|s] <pattern>` and `autoaccept list`.
    fn trade_accept_list(
        &mut self,
        verb: &str,
        pattern: &str,
        typed: bool,
    ) -> Result<String, String> {
        if verb.starts_with("list") {
            let names = self.accept_patterns();
            for (i, p) in names.iter().enumerate() {
                self.tell(format!(" [{}] {p}", i + 1));
            }
            return Ok(if names.is_empty() {
                "Auto Accept List: (nobody)".to_owned()
            } else {
                "Auto Accept List:".to_owned()
            });
        }
        let (add, scope) = match verb {
            "add" => (true, ""),
            "addg" => (true, "g"),
            "adds" => (true, "s"),
            "remove" => (false, ""),
            "removeg" => (false, "g"),
            "removes" => (false, "s"),
            _ => return Err(USAGE.to_owned()),
        };
        if pattern.is_empty() {
            return Err(USAGE.to_owned());
        }
        if add && !typed {
            return Err(
                "AutoTrade: a meta or a route can't add to the auto-accept list. Type it \
                 yourself, or use RynthSuite Settings."
                    .to_owned(),
            );
        }
        let Some([own, server, every]) = self.trade_dirs() else {
            return Err("AutoTrade cannot save the list. Settings folder missing.".to_owned());
        };
        let (dir, whom) = match scope {
            "g" => (every, "all of your characters on every server"),
            "s" => (server, "all of your characters on this server"),
            _ => (own, "this character"),
        };
        let path = dir.join(ACCEPT_LIST);
        let mut names = read_names(&path).map_err(|why| {
            format!(
                "AutoTrade: {} could not be read, so it is left as it is: {why}",
                path.display()
            )
        })?;
        let there = names.iter().position(|n| n == pattern);
        let said = if add {
            if there.is_some() {
                return Ok(format!(
                    "AutoTrade: '{pattern}' is already on the auto-accept list for {whom}."
                ));
            }
            name_pattern(pattern).map_err(|why| format!("AutoTrade: {why}"))?;
            names.push(pattern.to_owned());
            format!("AutoTrade: added '{pattern}' to the auto-accept list for {whom}.")
        } else {
            let Some(i) = there else {
                return Ok(format!(
                    "AutoTrade: '{pattern}' isn't on the auto-accept list for {whom}."
                ));
            };
            names.remove(i);
            format!("AutoTrade: removed '{pattern}' from the auto-accept list for {whom}.")
        };
        write_names(&path, &names)
            .map_err(|why| format!("AutoTrade: couldn't save {}: {why}", path.display()))?;
        Ok(said)
    }

    /// `status`: the first line to say, the rest told after it.
    fn trade_status(&mut self) -> String {
        let s = self.autotrade.settings.clone();
        let on = |b: bool| if b { "on" } else { "off" };
        let doing = self
            .autotrade
            .run
            .as_ref()
            .map_or_else(|| "idle".to_owned(), |r| r.session.doing());
        self.tell(format!("  {doing}"));
        if let Some(why) = self.trade_refusal() {
            self.tell(format!("  Nothing runs now: {why}"));
        }
        let t = &self.autotrade.seen;
        let accepted = |b: bool| if b { " (accepted)" } else { "" };
        let trade = match t.partner.filter(|_| t.open) {
            Some(_) => format!(
                "  Trade open with {}: you {} item(s){}, them {}{}.",
                t.partner_name,
                t.mine.len(),
                accepted(t.accepted),
                t.theirs.len(),
                accepted(t.partner_accepted)
            ),
            None => "  No trade open.".to_owned(),
        };
        self.tell(trade);
        let names = self.accept_patterns().len();
        self.tell(format!("  Auto-accept names: {names}."));
        if let Some(dirs) = self.trade_dirs() {
            let dirs: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
            self.tell(format!(
                "  Profiles: <Partner Name>.utl or default.utl in {}",
                dirs.join(", ")
            ));
        }
        format!(
            "AutoTrade: {}, test mode {}, auto accept {}, only main pack {}.",
            if s.enabled { "enabled" } else { "disabled" },
            on(s.test_mode),
            on(s.auto_accept),
            on(s.only_main_pack)
        )
    }

    /// The host's answer to an action, if it is the run's.
    pub(super) fn trade_settled(&mut self, host_id: i64, result: &Result<(), String>) {
        if self.autotrade.waiting != Some(host_id) {
            return;
        }
        let now = self.autotrade.now;
        if let Some(run) = &mut self.autotrade.run {
            run.session.answered(now, result);
        }
    }

    /// One frame of AutoTrade: the trade window read, a run started, stepped or stopped, and a
    /// listed partner's accept answered.
    pub(super) fn trade_step(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        chat_out: &mut Vec<String>,
    ) {
        let now = frame.local_time;
        self.autotrade.now = now;
        self.autotrade.completed = self
            .autotrade
            .completed
            .saturating_add(seen::trades_completed(frame));
        let seen = seen::trade_seen(frame, self.autotrade.completed);
        let partner = seen.partner.filter(|_| seen.open);
        // A trade open before the first look starts nothing.
        let opened = partner.is_some() && self.autotrade.partner.is_some_and(|p| p != partner);
        self.autotrade.partner = Some(partner);
        self.autotrade.seen = seen.clone();

        let aside = self.buying_from(&seen.partner_name);
        if opened && self.autotrade.settings.enabled && !aside {
            let said = self.start_trading(None).unwrap_or_else(|why| why);
            self.tell(said);
        }
        if self.autotrade.run.is_some() {
            if let Some(why) = self.trade_refusal() {
                self.tell(format!("AutoTrade: {why}"));
                self.autotrade.end();
            } else {
                self.trade_run(frame, actions, &seen);
            }
        }

        let patient = self.autotrade.run.is_none() && !aside && self.trade_refusal().is_none();
        if !patient {
            self.autotrade.acceptor = Acceptor::default();
        } else if seen.partner_accepted {
            let mut acceptor = std::mem::take(&mut self.autotrade.acceptor);
            let listed = |name: &str| rules::listed(name, &self.accept_patterns()).is_some();
            let reply = acceptor.watch(now, &seen, &listed);
            self.autotrade.acceptor = acceptor;
            match reply {
                Some(Reply::Accept(name)) if self.autotrade.settings.test_mode => {
                    self.tell(format!(
                        "AutoTrade test mode would have accepted {name}'s trade."
                    ));
                }
                Some(Reply::Accept(name)) => {
                    accept(frame);
                    let said = format!("Trade accepted: {name}");
                    self.tell(said.clone());
                    self.think(frame, &said, chat_out);
                }
                Some(Reply::Changed(name)) => self.tell(format!(
                    "AutoTrade: {name} changed the trade after accepting, so I didn't accept."
                )),
                None => {}
            }
        } else {
            self.autotrade.acceptor = Acceptor::default();
        }

        for partner in std::mem::take(&mut self.autotrade.finished) {
            let said = format!("AutoTrade finished: {partner}");
            if self.autotrade.settings.test_mode || !self.think(frame, &said, chat_out) {
                self.tell(said);
            }
        }
    }

    /// Send `said` to oneself, for a meta to wait on, when Think is on: whether it went.
    fn think(&self, frame: &HookFrame<'_>, said: &str, chat_out: &mut Vec<String>) -> bool {
        let me = frame
            .world
            .player
            .and_then(|p| frame.world.weenie(p))
            .map(|w| w.pwd.name.trim().to_owned())
            .filter(|n| !n.is_empty());
        match me.filter(|_| self.autotrade.settings.think) {
            Some(me) => {
                chat_out.push(format!("/tell {me}, {said}"));
                true
            }
            None => false,
        }
    }

    /// The run's step, and what it asks carried out.
    fn trade_run(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        seen: &TradeSeen,
    ) {
        let now = frame.local_time;
        let Some(mut run) = self.autotrade.run.take() else {
            return;
        };
        let busy = frame.world.item_run.is_some()
            || frame.world.loot_all.is_some()
            || frame.world.ready_for_inventory_request().is_err();
        let opts = Options {
            trusted: run.trusted,
            ..self.autotrade.settings.options()
        };
        let in_use = self.items_in_use();
        let outs = {
            let frame: &HookFrame<'_> = frame;
            let looting = &mut self.looting;
            let Run {
                session,
                profile,
                judged,
                ..
            } = &mut run;
            session.step(now, seen, busy, opts, &mut || {
                carried(frame, looting, &in_use, profile, judged)
            })
        };
        let mut done = false;
        for out in outs {
            let (name, args) = match out {
                Out::Appraise(id) => ("act.appraise", Value::map().with("id", id)),
                Out::Split { item, count } => (
                    "items.split",
                    Value::map().with("id", item).with("count", count),
                ),
                Out::Add(id) => ("trade.add", Value::map().with("id", id)),
                Out::Accept => {
                    accept(frame);
                    continue;
                }
                Out::Line(line) => {
                    self.tell(line);
                    continue;
                }
                Out::Done => {
                    done = true;
                    continue;
                }
            };
            let sent =
                crate::actions::plan(name, &args, frame).and_then(|p| actions.push(NATIVE, p, now));
            match sent {
                Ok(id) => self.autotrade.waiting = Some(id),
                Err(why) => run.session.answered(now, &Err(why.to_string())),
            }
        }
        self.autotrade.run = Some(run);
        if done {
            self.autotrade.end();
        }
    }

    /// The names the character uses: the Items window's weapons, casters, essences and
    /// consumables, and the weapons the monster rules name.
    pub(super) fn items_in_use(&self) -> BTreeSet<String> {
        let c = self.combat.settings();
        let ruled = c.rules.rules.iter().flat_map(|r| {
            let weapon = match &r.weapon {
                WeaponChoice::Named(n) => Some(n.clone()),
                _ => None,
            };
            weapon.into_iter().chain(r.off_hand_item.clone())
        });
        c.weapons
            .iter()
            .cloned()
            .chain(c.weapon.clone())
            .chain(c.caster.clone())
            .chain(c.pets.iter().cloned())
            .chain(ruled)
            .chain(
                items::assist_rows(&self.doc.section("items"))
                    .into_iter()
                    .map(|(n, _)| n),
            )
            .chain(self.in_force.heal.items.iter().cloned())
            .map(|n| n.trim().to_lowercase())
            .filter(|n| !n.is_empty())
            .collect()
    }
}

/// Accept the trade as it is on screen this frame, at once: nothing is queued, so what was checked
/// is what is accepted.
fn accept(frame: &mut HookFrame<'_>) {
    let t = frame.view.trade();
    frame.request(UiRequest::TradeAccept {
        displayed_self: t.self_rows.len(),
        displayed_partner: t.partner_rows.len(),
    });
}

/// Everything carried and worn, as the rules see it.
fn carried(
    frame: &HookFrame<'_>,
    looting: &mut super::inventory::Looting,
    in_use: &BTreeSet<String>,
    profile: &Profile,
    judged: &mut Judged,
) -> Vec<Item> {
    let world = frame.world;
    let view = frame.view;
    let Some(me) = world.player else {
        return Vec::new();
    };
    let matcher = looting.matcher(frame);
    let side = view.contained_containers(me);
    let mut ids: Vec<ObjectId> = std::iter::once(me)
        .chain(side.iter().copied())
        .flat_map(|p| view.container_contents(p).iter().copied())
        .collect();
    ids.extend(side.iter().copied());
    ids.extend(view.equipment(me).iter().map(|(i, _)| *i));
    let mut seen = BTreeSet::new();
    ids.retain(|i| seen.insert(*i));
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(w) = world.weenie(id) else { continue };
        let stack = u32::from(w.pwd.stack_size.unwrap_or(1)).max(1);
        let safety = view.sell_safety(id);
        let worn = safety.worn
            || w.pwd.wielder_id == Some(me)
            || view.equipment(me).iter().any(|(i, _)| *i == id);
        let facts = Facts {
            appraised: world.appraisal.get(id).is_some(),
            worn,
            pack: side.contains(&id) || w.is_container() || crate::reads::class_of(w).0 == FOCUS,
            keep_marked: looting.marked_keep(id),
            in_use: in_use.contains(&w.pwd.name.trim().to_lowercase()),
            attuned: safety.attuned || crate::reads::int(world, id, ATTUNED).is_some_and(|v| v > 0),
            // Bonded (1) and sticky (2); slippery items are below nought.
            bonded: crate::reads::int(world, id, BONDED).is_some_and(|v| v > 0),
            retained: safety.retained,
            rare: safety.rare,
            tinkered: safety.tinkered,
            imbued: safety.imbued,
            inscribed: safety.inscribed,
        };
        let stamp = (w.pwd.wcid, stack, world.appraisal.delivery(id));
        let say = match judged.get(&id.0) {
            Some((s, say)) if *s == stamp => say.clone(),
            _ => {
                let say = judge(profile, world, &matcher.of(frame, id), id);
                judged.insert(id.0, (stamp, say.clone()));
                say
            }
        };
        out.push(Item {
            id: id.0,
            name: w.pwd.name.clone(),
            stack,
            main_pack: !worn && w.pwd.container_id == Some(me),
            facts,
            say,
        });
    }
    out
}
