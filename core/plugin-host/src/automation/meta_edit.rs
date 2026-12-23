//! A meta open for editing, as RynthAi keeps one (RynthSuite `vps/release/2026.12.12.2`): its
//! rules in RynthAi's `MetaRule` shape, read from a `.af` by a port of `AfFileParser` or from a
//! `.met` by a port of `MetFileParser`, and written back by a port of `AfFileWriter` in RynthAi's
//! own text, line for line. `MetaRuleEdits` (how an edited rule replaces the one that runs) and
//! `MetaSaver` (every write of the meta's file, with its result) are here too.
//!
//! A rule's condition and action data keep RynthAi's encodings: an item count is "name,count",
//! a monster name count "name,metres,count", a priority count "count,metres", time on a spell
//! "spell,seconds", a watchdog "state;metres;seconds", an option "option;value", a read option
//! "variable;option" and a view "name;xml".

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub mod af_read;
pub mod af_write;
pub mod met_read;

#[cfg(test)]
mod tests;

/// A rule's condition, in RynthAi's `MetaConditionType` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Cond {
    #[default]
    Never,
    Always,
    All,
    Any,
    ChatMessage,
    PackSlotsLe,
    SecondsInStateGe,
    CharacterDeath,
    AnyVendorOpen,
    VendorClosed,
    ItemCountLe,
    ItemCountGe,
    MobsByName,
    MobsByPriority,
    NeedToBuff,
    NoMobsWithin,
    LandblockEq,
    LandcellEq,
    PortalEntered,
    PortalExited,
    Not,
    SecondsInStatePGe,
    SpellTimeGe,
    SpellTimeLe,
    BurdenGe,
    RouteDistGe,
    Expression,
    ChatCapture,
    NavEmpty,
    HealthLe,
    HealthPercentGe,
    ManaLe,
    ManaPercentGe,
    StaminaLe,
    VitaeGe,
    NoKillsInMinutes,
}

/// A rule's action, in RynthAi's `MetaActionType` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Act {
    #[default]
    None,
    Chat,
    SetState,
    EmbedNav,
    DoAll,
    CallState,
    Return,
    Expression,
    ChatExpression,
    SetWatchdog,
    ClearWatchdog,
    GetOption,
    SetOption,
    CreateView,
    DestroyView,
    DestroyAllViews,
}

/// Every condition with its `.af` keyword and the label RynthAi's panel shows (`MetaSchema`).
pub const CONDITIONS: [(Cond, &str, &str); 36] = [
    (Cond::Never, "Never", "Never"),
    (Cond::Always, "Always", "Always"),
    (Cond::All, "All", "All"),
    (Cond::Any, "Any", "Any"),
    (Cond::ChatMessage, "ChatMatch", "Chat Message"),
    (Cond::PackSlotsLe, "MainSlotsLE", "Pack Slots <="),
    (
        Cond::SecondsInStateGe,
        "SecsInStateGE",
        "Seconds in State >=",
    ),
    (Cond::CharacterDeath, "Death", "Character Death"),
    (Cond::AnyVendorOpen, "VendorOpen", "Any Vendor Open"),
    (Cond::VendorClosed, "VendorClosed", "Vendor Closed"),
    (Cond::ItemCountLe, "ItemCountLE", "Inventory Item Count <="),
    (Cond::ItemCountGe, "ItemCountGE", "Inventory Item Count >="),
    (
        Cond::MobsByName,
        "MobsInDist_Name",
        "Monster Name Count Within Distance",
    ),
    (
        Cond::MobsByPriority,
        "MobsInDist_Priority",
        "Monster Priority Count Within Distance",
    ),
    (Cond::NeedToBuff, "NeedToBuff", "Need To Buff"),
    (
        Cond::NoMobsWithin,
        "NoMobsInDist",
        "No Monsters Within Distance",
    ),
    (Cond::LandblockEq, "BlockE", "Landblock =="),
    (Cond::LandcellEq, "CellE", "Landcell =="),
    (Cond::PortalEntered, "IntoPortal", "Portalspace Entered"),
    (Cond::PortalExited, "ExitPortal", "Portalspace Exited"),
    (Cond::Not, "Not", "Not"),
    (
        Cond::SecondsInStatePGe,
        "PSecsInStateGE",
        "Seconds in State (P) >=",
    ),
    (Cond::SpellTimeGe, "SecsOnSpellGE", "Time Left On Spell >="),
    (Cond::SpellTimeLe, "SecsOnSpellLE", "Time Left On Spell <="),
    (Cond::BurdenGe, "BuPercentGE", "Burden Percentage >="),
    (Cond::RouteDistGe, "DistToRteGE", "Dist Any Route PT >="),
    (Cond::Expression, "Expr", "Expression"),
    (Cond::ChatCapture, "ChatCapture", "Chat Message Capture"),
    (Cond::NavEmpty, "NavEmpty", "Navroute Empty"),
    (Cond::HealthLe, "MainHealthLE", "Main Health <="),
    (Cond::HealthPercentGe, "MainHealthPHE", "Main Health % >="),
    (Cond::ManaLe, "MainManaLE", "Main Mana <="),
    (Cond::ManaPercentGe, "MainManaPHE", "Main Mana % >="),
    (Cond::StaminaLe, "MainStamLE", "Main Stam <="),
    (Cond::VitaeGe, "VitaePHE", "Vitae % >="),
    (
        Cond::NoKillsInMinutes,
        "NoKillsInMins",
        "No Kills Within Minutes",
    ),
];

/// Every action with its `.af` keyword and the label RynthAi's panel shows (`MetaSchema`).
pub const ACTIONS: [(Act, &str, &str); 16] = [
    (Act::None, "None", "None"),
    (Act::Chat, "Chat", "Chat Command"),
    (Act::SetState, "SetState", "Set Meta State"),
    (Act::EmbedNav, "EmbedNav", "Embedded Nav Route"),
    (Act::DoAll, "DoAll", "All"),
    (Act::CallState, "CallState", "Call Meta State"),
    (Act::Return, "Return", "Return From Call"),
    (Act::Expression, "DoExpr", "Expression Action"),
    (Act::ChatExpression, "ChatExpr", "Chat Expression"),
    (Act::SetWatchdog, "SetWatchdog", "Set Watchdog"),
    (Act::ClearWatchdog, "ClearWatchdog", "Clear Watchdog"),
    (Act::GetOption, "GetOpt", "Get RA Option"),
    (Act::SetOption, "SetOpt", "Set RA Option"),
    (Act::CreateView, "CreateView", "Create View"),
    (Act::DestroyView, "DestroyView", "Destroy View"),
    (Act::DestroyAllViews, "DestroyAllViews", "Destroy All Views"),
];

impl Cond {
    /// The condition numbered `i` in RynthAi's order.
    #[must_use]
    pub fn from_index(i: usize) -> Option<Self> {
        CONDITIONS.get(i).map(|c| c.0)
    }
    /// Its number in RynthAi's order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
    /// Its `.af` keyword.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        CONDITIONS[self as usize].1
    }
    /// The label RynthAi's panel shows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        CONDITIONS[self as usize].2
    }
    /// The condition a keyword names, any case (`MetaSchema.TryCondition`).
    #[must_use]
    pub fn of_keyword(k: &str) -> Option<Self> {
        CONDITIONS.iter().find(|c| ci_eq(c.1, k)).map(|c| c.0)
    }
    /// All, Any and Not hold other conditions.
    #[must_use]
    pub const fn is_group(self) -> bool {
        matches!(self, Self::All | Self::Any | Self::Not)
    }
}

impl Act {
    /// The action numbered `i` in RynthAi's order.
    #[must_use]
    pub fn from_index(i: usize) -> Option<Self> {
        ACTIONS.get(i).map(|a| a.0)
    }
    /// Its number in RynthAi's order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
    /// Its `.af` keyword.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        ACTIONS[self as usize].1
    }
    /// The label RynthAi's panel shows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        ACTIONS[self as usize].2
    }
    /// The action a keyword names, any case (`MetaSchema.TryAction`).
    #[must_use]
    pub fn of_keyword(k: &str) -> Option<Self> {
        ACTIONS.iter().find(|a| ci_eq(a.1, k)).map(|a| a.0)
    }
}

/// One rule, as RynthAi's `MetaRule`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaRule {
    pub state: String,
    pub condition: Cond,
    pub condition_data: String,
    pub action: Act,
    pub action_data: String,
    /// The conditions an All, Any or Not holds.
    pub children: Vec<MetaRule>,
    /// The actions a DoAll takes.
    pub action_children: Vec<MetaRule>,
    /// A Call Meta State's return state; empty means the calling rule's state.
    pub call_return_state: String,
    /// A Chat Message Capture's chat types ("2;4"); empty matches every one.
    pub chat_colors: String,
    pub enabled: bool,
    /// The name the panel finds the rule by (a `~~ @name` line).
    pub name: String,
    /// A `.met`'s client dialog condition. It is Never here and `dialog_popup` to the runner.
    pub dialog_popup: bool,
}

impl Default for MetaRule {
    fn default() -> Self {
        Self {
            state: "Default".into(),
            condition: Cond::Never,
            condition_data: String::new(),
            action: Act::None,
            action_data: String::new(),
            children: Vec::new(),
            action_children: Vec::new(),
            call_return_state: String::new(),
            chat_colors: String::new(),
            enabled: true,
            name: String::new(),
            dialog_popup: false,
        }
    }
}

impl MetaRule {
    /// A new rule in `state`.
    #[must_use]
    pub fn in_state(state: &str) -> Self {
        Self {
            state: state.to_owned(),
            ..Self::default()
        }
    }
}

/// Whether two names are the same, any case (.NET's `OrdinalIgnoreCase`).
#[must_use]
pub fn ci_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.eq_ignore_ascii_case(b) || a.to_uppercase() == b.to_uppercase()
}

/// Embedded routes by name, any case, in the order they came: a route is its canonical uTank2
/// `.nav` lines, as RynthAi keeps it (`LoadedMeta.EmbeddedNavs`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Navs(pub Vec<(String, Vec<String>)>);

impl Navs {
    /// The route named `name`, any case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Vec<String>> {
        self.0.iter().find(|(k, _)| ci_eq(k, name)).map(|(_, v)| v)
    }
    /// Puts `lines` under `name`; a route of that name already there keeps its spelling.
    pub fn set(&mut self, name: &str, lines: Vec<String>) {
        if let Some(e) = self.0.iter_mut().find(|(k, _)| ci_eq(k, name)) {
            e.1 = lines;
        } else {
            self.0.push((name.to_owned(), lines));
        }
    }
    /// Takes the route named `name` out.
    pub fn remove(&mut self, name: &str) {
        self.0.retain(|(k, _)| !ci_eq(k, name));
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// The key `name` is kept under, any case and with stray brackets (`MetaNavEmbedding.FindKey`).
    #[must_use]
    pub fn find_key(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(k, _)| ci_eq(k, name))
            .or_else(|| self.0.iter().find(|(k, _)| ci_eq(&clean_nav_name(k), name)))
            .map(|(k, _)| k.clone())
    }
}

/// A meta as read from a file (`LoadedMeta`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadedMeta {
    pub rules: Vec<MetaRule>,
    pub navs: Navs,
    /// What did not read, said for the player.
    pub warnings: Vec<String>,
    /// Every `STATE:` the `.af` declares, in file order, rules or not.
    pub declared_states: Vec<String>,
}

impl LoadedMeta {
    /// A blank meta: it declares a state, has no rules and read cleanly.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.rules.is_empty() && !self.declared_states.is_empty() && self.warnings.is_empty()
    }

    /// The state a meta starts in: Default when it has one, else its first rule's state.
    #[must_use]
    pub fn start_state(&self) -> String {
        if !self.rules.is_empty() {
            return start_state(&self.rules);
        }
        if let Some(s) = self.declared_states.iter().find(|s| ci_eq(s, "Default")) {
            return s.clone();
        }
        self.declared_states
            .first()
            .cloned()
            .unwrap_or_else(|| "Default".into())
    }
}

/// The state a meta of `rules`, in its file's order, starts in.
#[must_use]
pub fn start_state(rules: &[MetaRule]) -> String {
    rules
        .iter()
        .find(|r| ci_eq(&r.state, "Default"))
        .or(rules.first())
        .map_or_else(|| "Default".into(), |r| r.state.clone())
}

/// VTank's name for a route with no file name.
pub const NONE_ROUTE: &str = "None";

/// A route name without whitespace round it and without brackets that wrap it or have no
/// partner: `[None]`, `None]` and `[None` are all `None`, and `Hive [East]` keeps its brackets
/// (`EmbedNavName.Clean`).
#[must_use]
pub fn clean_nav_name(name: &str) -> String {
    let mut s: String = name.trim().to_owned();
    for _ in 0..4 {
        if s.is_empty() {
            break;
        }
        let open = s.starts_with('[');
        let close = s.ends_with(']');
        if open && close && s.len() >= 2 && balanced(&s[1..s.len() - 1]) {
            s = s[1..s.len() - 1].trim().to_owned();
        } else if close && !s.contains('[') {
            s = s[..s.len() - 1].trim().to_owned();
        } else if open && !s.contains(']') {
            s = s[1..].trim().to_owned();
        } else {
            break;
        }
    }
    s
}

/// VTank's "[None]", any case and with stray brackets.
#[must_use]
pub fn is_none_route(name: &str) -> bool {
    ci_eq(&clean_nav_name(name), NONE_ROUTE)
}

fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth -= 1;
            if depth < 0 {
                return false;
            }
        }
    }
    depth == 0
}

/// Two state names in the order RynthAi's writer puts states: .NET's default string order under
/// an English culture, where punctuation comes before digits and digits before letters, letters
/// go by the alphabet whatever their case, and a small letter comes before its capital only when
/// everything else is the same.
#[must_use]
pub fn culture_order(a: &str, b: &str) -> Ordering {
    fn weight(c: char) -> (u8, u32) {
        const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
        if c.is_whitespace() {
            (0, c as u32)
        } else if let Some(i) = PUNCT.find(c) {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: a short list.
            (1, i as u32)
        } else if c.is_ascii_digit() {
            (2, c as u32)
        } else if c.is_alphabetic() {
            let low = c.to_lowercase().next().unwrap_or(c);
            (3, low as u32)
        } else {
            (1, 0x100 + c as u32)
        }
    }
    let primary = a.chars().map(weight).cmp(b.chars().map(weight));
    if primary != Ordering::Equal {
        return primary;
    }
    for (x, y) in a.chars().zip(b.chars()) {
        if x != y {
            return match (x.is_lowercase(), y.is_lowercase()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => x.cmp(&y),
            };
        }
    }
    a.len().cmp(&b.len())
}

// ── Rule edits (MetaRuleEdits) ───────────────────────────────────────────────

/// Puts `edited` at `index` in place of the rule there, keeping the fields the panel does not
/// send (a Call Meta State's return state, a Chat Message Capture's chat types). False when
/// `index` is not a rule's.
pub fn replace_rule(rules: &mut [MetaRule], index: usize, mut edited: MetaRule) -> bool {
    let Some(old) = rules.get(index) else {
        return false;
    };
    keep_hidden(old, &mut edited);
    rules[index] = edited;
    true
}

/// Copies a Call Meta State's return state, a Chat Message Capture's chat types and a Never's
/// client dialog mark from `from` into an edited copy that still has that action or condition
/// and carries none of its own, and the same for the children by place.
pub fn keep_hidden(from: &MetaRule, to: &mut MetaRule) {
    if to.action == Act::CallState
        && from.action == Act::CallState
        && to.call_return_state.is_empty()
    {
        to.call_return_state.clone_from(&from.call_return_state);
    }
    if to.condition == Cond::ChatCapture
        && from.condition == Cond::ChatCapture
        && to.chat_colors.is_empty()
    {
        to.chat_colors.clone_from(&from.chat_colors);
    }
    if to.condition == Cond::Never && from.condition == Cond::Never {
        to.dialog_popup = from.dialog_popup;
    }
    for (f, t) in from.children.iter().zip(to.children.iter_mut()) {
        keep_hidden(f, t);
    }
    for (f, t) in from
        .action_children
        .iter()
        .zip(to.action_children.iter_mut())
    {
        keep_hidden(f, t);
    }
}

/// The route names a rule's Embedded Nav Route actions use, first seen first, any case
/// (`MetaNavEmbedding.RouteNames`).
#[must_use]
pub fn route_names(rules: &[MetaRule]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for r in rules {
        collect_routes(r, &mut names);
    }
    names
}

fn collect_routes(rule: &MetaRule, names: &mut Vec<String>) {
    if rule.action == Act::EmbedNav && !rule.action_data.trim().is_empty() {
        let name = clean_nav_name(rule.action_data.split(';').next().unwrap_or_default());
        if !name.is_empty() && !names.iter().any(|n| ci_eq(n, &name)) {
            names.push(name);
        }
    }
    for c in &rule.action_children {
        collect_routes(c, names);
    }
    for c in &rule.children {
        collect_routes(c, names);
    }
}

/// Copies in every route the rules name that the meta does not carry yet, from the routes
/// folder (`MetaNavEmbedding.EmbedMissing`): the names copied.
pub fn embed_missing(rules: &[MetaRule], navs: &mut Navs, folder: &Path) -> Vec<String> {
    let mut done = Vec::new();
    for name in route_names(rules) {
        if navs.find_key(&name).is_some() {
            continue;
        }
        if let Some(lines) = read_route(folder, &name) {
            navs.set(&name, lines);
            done.push(name);
        }
    }
    done
}

/// `<folder>/<name>.nav` as a meta keeps it, when it is a route with points; a name that leaves
/// the folder, "[None]" and a file that does not read give `None` (`MetaNavEmbedding.TryRead`).
#[must_use]
pub fn read_route(folder: &Path, name: &str) -> Option<Vec<String>> {
    if folder.as_os_str().is_empty() || name.trim().is_empty() || is_none_route(name) {
        return None;
    }
    let path = folder.join(format!("{name}.nav"));
    let inside = path
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    if !inside || !super::files::stays_inside(name) {
        return None;
    }
    let (text, _) = super::loot_edit::decode(&std::fs::read(&path).ok()?);
    let lines: Vec<String> = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_owned)
        .collect();
    let mut lines = lines;
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let follow = lines.get(1).is_some_and(|t| t.trim() == "3");
    let points = lines
        .get(2)
        .and_then(|n| n.trim().parse::<i64>().ok())
        .unwrap_or(0);
    (lines.len() >= 3 && lines[0].contains("uTank2 NAV") && (points > 0 || follow)).then_some(lines)
}

// ── Saving (MetaSaver) ───────────────────────────────────────────────────────

/// The result of the last save, refusal or note, for the panel's Saved indicator
/// (`MetaSaver`'s `Seq`, `LastOk`, `LastText` and `LastPath`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveResult {
    /// Counts results; none yet this session is 0.
    pub seq: u64,
    pub ok: bool,
    pub text: String,
    pub path: String,
}

/// Every write of the meta's file, each with one result.
#[derive(Debug, Clone, Default)]
pub struct MetaSaver {
    pub last: SaveResult,
    /// The files backed up this session: the first save of a file this session copies it to
    /// `<file>.bak` first.
    pub backed_up: Vec<PathBuf>,
    /// The lines written to the log, oldest first, for the host to pass on.
    pub log: Vec<String>,
    /// The meta's file as it was when it was loaded or last written here.
    seen: Option<(PathBuf, Option<FileMark>)>,
    /// A line for chat the last save left, for the host to take.
    pub to_say: Option<String>,
    /// The file changed on disk and chat was told, until it is loaded or written again.
    changed_said: bool,
}

/// A file's length and the time it was written, which change when someone else writes it.
type FileMark = (u64, Option<std::time::SystemTime>);

/// `path`'s mark now, none when there is no such file.
fn file_mark(path: &Path) -> Option<FileMark> {
    let m = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    Some((m.len(), m.modified().ok()))
}

/// The `.af` a `.met` is saved as: the one beside it, or with the first free number after its
/// name ("Hunt 2.af") when that file is already there.
fn free_af_beside(met: &Path) -> PathBuf {
    let plain = met.with_extension("af");
    if !plain.exists() {
        return plain;
    }
    let stem = met
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    (2u32..)
        .map(|n| met.with_file_name(format!("{stem} {n}.af")))
        .find(|p| !p.exists())
        .unwrap_or(plain)
}

impl MetaSaver {
    /// `path` was loaded as the meta's file: an edit is written over it only as it is now.
    pub fn loaded(&mut self, path: &Path) {
        self.seen = Some((path.to_path_buf(), file_mark(path)));
        self.changed_said = false;
        self.to_say = None;
    }

    /// Whether someone else wrote `path` since it was loaded or last written here.
    fn changed_on_disk(&self, path: &Path) -> bool {
        let Some((known, mark)) = &self.seen else {
            return false;
        };
        let now = file_mark(path);
        known == path && now.is_some() && now != *mark
    }

    /// Writes the rules after an edit to `path`, the meta's file. A `.met` is saved as the `.af`
    /// beside it, under the first free name when that file is already there, and `path` becomes
    /// that `.af`. A file someone else wrote since it was loaded is left as it is. `change` names
    /// the edit for the log. True when the file was written.
    pub fn save_current(
        &mut self,
        path: &mut String,
        rules: &[MetaRule],
        navs: &mut Navs,
        nav_folder: &Path,
        change: &str,
    ) -> bool {
        if path.is_empty() {
            return self.refuse(
                "Changes not saved. Use Save As to name this meta and enable autosave.",
                path,
                change,
            );
        }
        let mut note = String::new();
        let p = PathBuf::from(&*path);
        let mut to = path.clone();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("met")) {
            to = free_af_beside(&p).to_string_lossy().into_owned();
            note = " (converted from the .met, which is left untouched)".into();
        }
        path.clone_from(&to);
        if self.changed_on_disk(Path::new(&to)) {
            let name = Path::new(&to)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let why = format!(
                "because {name} changed on disk after it was loaded. Load it again to take that change, or use Save As to write these rules."
            );
            if !std::mem::replace(&mut self.changed_said, true) {
                self.to_say = Some(format!("The meta was not saved, {why}"));
            }
            return self.refuse(&format!("Not saved, {why}"), &to, change);
        }
        self.save_to(&to, rules, navs, nav_folder, change, &note)
    }

    /// Writes the rules to `path`, with `note` after the result's words.
    pub fn save_to(
        &mut self,
        path: &str,
        rules: &[MetaRule],
        navs: &mut Navs,
        nav_folder: &Path,
        change: &str,
        note: &str,
    ) -> bool {
        let mut note = note.to_owned();
        let embedded = embed_missing(rules, navs, nav_folder);
        if !embedded.is_empty() {
            let one = embedded.len() == 1;
            note += &format!(
                ", and the route{} {} {} now inside the meta",
                if one { "" } else { "s" },
                embedded.join(", "),
                if one { "is" } else { "are" }
            );
        }
        let count = rules.len();
        let mut states: Vec<&str> = Vec::new();
        for r in rules {
            if !states.iter().any(|s| ci_eq(s, &r.state)) {
                states.push(&r.state);
            }
        }
        let text = af_write::write(rules, navs);
        let written = self.write_file(Path::new(path), &text);
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match written {
            Ok(()) => {
                self.loaded(Path::new(path));
                self.record(
                    true,
                    format!(
                        "Saved {name} ({count} rule{}){note}",
                        if count == 1 { "" } else { "s" }
                    ),
                    path,
                );
                self.log.push(format!(
                    "[RynthAi] Meta saved: {path} ({count} rules, {} states; {change}){note}",
                    states.len()
                ));
                true
            }
            Err(why) => {
                self.record(false, format!("Not saved to {name}. {why}"), path);
                self.log.push(format!(
                    "[RynthAi] Meta NOT saved: {path} ({change}): {why}"
                ));
                false
            }
        }
    }

    /// Writes `text` to `path`, backing the file up first on its first save this session, and
    /// clearing a read-only mark as RynthAi's `DataWriteGuard` does. The text goes to a file
    /// beside it that then takes its place, so a write cut short leaves the meta whole.
    fn write_file(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        if path.is_file() && !self.backed_up.iter().any(|p| p == path) {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            std::fs::copy(path, PathBuf::from(bak)).map_err(|e| e.to_string())?;
            self.backed_up.push(path.to_path_buf());
        }
        if let Ok(meta) = std::fs::metadata(path) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)] // LINT-OK: as RynthAi does.
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(path, perms);
            }
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let moved = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
        if moved.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        moved.map_err(|e| e.to_string())
    }

    /// An edit that was not applied or written, and why. False.
    pub fn refuse(&mut self, text: &str, path: &str, change: &str) -> bool {
        self.record(false, text.to_owned(), path);
        self.log.push(format!("[RynthAi] Meta {change}: {text}"));
        false
    }

    /// A command that needed no write, or a load: a result all the same.
    pub fn note(&mut self, text: &str, path: &str) {
        self.record(true, text.to_owned(), path);
    }

    fn record(&mut self, ok: bool, text: String, path: &str) {
        self.last.seq += 1;
        self.last.ok = ok;
        self.last.text = text;
        self.last.path = path.to_owned();
    }
}

/// The rules as written, read as the runner reads a meta. A `.met`'s client dialog condition
/// goes to the runner under main's name for it.
///
/// # Errors
/// The written text does not read.
pub fn runner_meta(
    rules: &[MetaRule],
    navs: &Navs,
) -> Result<(String, pyreal_plugin_api::Value), String> {
    use pyreal_plugin_api::Value;
    fn name_dialogs(rule: &MetaRule, cond: Option<&mut Value>) {
        let Some(Value::Map(c)) = cond else {
            return;
        };
        if rule.dialog_popup && rule.condition == Cond::Never {
            c.insert("kind".into(), Value::from("dialog_popup"));
        }
        if let Some(Value::List(inner)) = c.get_mut("data") {
            for (r, v) in rule.children.iter().zip(inner) {
                name_dialogs(r, Some(v));
            }
        }
    }
    let text = af_write::write(rules, navs);
    let mut parsed = crate::automation::files::metaf::parse(&text)?;
    if let Value::Map(m) = &mut parsed {
        if let Some(Value::List(read)) = m.get_mut("rules") {
            let order = crate::automation::meta_cmds::file_order(rules);
            for (i, v) in order.into_iter().zip(read) {
                if let Value::Map(r) = v {
                    name_dialogs(&rules[i], r.get_mut("condition"));
                }
            }
        }
    }
    Ok((text, parsed))
}

/// Whether the rules written to a `.af` and read back are the same rules.
#[must_use]
pub fn reads_back(rules: &[MetaRule]) -> bool {
    let bare = |t: &str| -> String { t.chars().filter(|c| !c.is_whitespace()).collect() };
    let text = af_write::write(rules, &Navs::default());
    let again = af_read::read(&text).rules;
    bare(&af_write::write(&again, &Navs::default())) == bare(&text)
}

/// [`runner_meta`] of rules whose texts hold a brace without its partner, which `.af` text can't
/// carry (a `.met` can). `None` when no text holds one, or the rules don't read for another reason.
#[must_use]
pub fn runner_meta_with_lone_braces(
    rules: &[MetaRule],
    navs: &Navs,
) -> Option<(String, pyreal_plugin_api::Value)> {
    use pyreal_plugin_api::Value;
    /// What stands for `{` and `}` while the rules are text.
    const STAND_INS: [char; 2] = ['\u{f07b}', '\u{f07d}'];
    fn hide(text: &mut String, hidden: &mut bool) {
        let mut open = 0i32;
        let lone = text.chars().any(|c| {
            open += i32::from(c == '{') - i32::from(c == '}');
            open < 0
        }) || open != 0;
        if lone {
            *text = text
                .replace('{', &STAND_INS[0].to_string())
                .replace('}', &STAND_INS[1].to_string());
            *hidden = true;
        }
    }
    fn hide_in(r: &mut MetaRule, hidden: &mut bool) {
        hide(&mut r.state, hidden);
        hide(&mut r.condition_data, hidden);
        hide(&mut r.call_return_state, hidden);
        if r.action != Act::EmbedNav {
            hide(&mut r.action_data, hidden);
        }
        for c in r.children.iter_mut().chain(&mut r.action_children) {
            hide_in(c, hidden);
        }
    }
    fn show(v: &mut Value) {
        match v {
            Value::Str(s) if s.contains(STAND_INS) => {
                *s = s.replace(STAND_INS[0], "{").replace(STAND_INS[1], "}");
            }
            Value::List(l) => l.iter_mut().for_each(show),
            Value::Map(m) => m.values_mut().for_each(show),
            _ => {}
        }
    }
    let (mut rules, mut hidden) = (rules.to_vec(), false);
    for r in &mut rules {
        hide_in(r, &mut hidden);
    }
    if !hidden {
        return None;
    }
    let (text, mut parsed) = runner_meta(&rules, navs).ok()?;
    show(&mut parsed);
    Some((text, parsed))
}

/// Whether `text` is a `.met` by what it holds: VTank's table named `CondAct`.
fn is_met_text(text: &str) -> bool {
    text.lines().nth(1).is_some_and(|l| l.trim() == "CondAct")
}

/// Whether `bytes`, the file `path` holds, read as a `.met`. What the file holds decides first:
/// `.af` text opens a state or a route and a `.met` starts with VTank's table. A file that is
/// neither goes by its name.
fn reads_as_met(path: &Path, bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    if crate::automation::files::metaf::is_metaf(text) {
        false
    } else {
        is_met_text(text)
            || path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("met"))
    }
}

/// Reads a meta file: a `.met` by VTank's table format, anything else as `.af` text.
#[must_use]
pub fn load(path: &Path) -> LoadedMeta {
    let Ok(bytes) = std::fs::read(path) else {
        return LoadedMeta::default();
    };
    if reads_as_met(path, &bytes) {
        met_read::read(&bytes)
    } else {
        af_read::read(&super::loot_edit::decode(&bytes).0)
    }
}
