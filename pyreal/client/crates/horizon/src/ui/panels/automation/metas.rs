//! The meta as the RynthAi panel and the Meta window show it: the metas folder, the one chosen, its
//! switch, its states and every rule under its state. The run controller fills [`MetasView`]; each
//! control goes back as an [`super::AutomationRequest::Meta`].

use std::path::PathBuf;

/// One state of the meta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaState {
    pub name: String,
    pub now: bool,
    /// How many rules it has.
    pub rules: usize,
}

/// One rule of the meta, as the Meta window lists it under its state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaRule {
    pub state: String,
    /// Its place in its state, from 1: the order its state's rules are checked.
    pub place: usize,
    /// The condition's lines: the first, then each further part led by "and" or "or".
    pub condition: Vec<String>,
    /// The action's lines: each action of a Do All on its own.
    pub action: Vec<String>,
    /// Turned off in the file.
    pub disabled: bool,
    /// Its condition is one Pyreal can't read.
    pub cannot: bool,
    /// It has run in this stay in the current state.
    pub ran: bool,
    /// What its condition reads now: "Now 41."
    pub reading: Option<String>,
}

/// What the run controller says of the meta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetasView {
    /// The folder's metas: file name, name and how many states.
    pub files: Vec<(String, String, usize)>,
    pub chosen: Option<String>,
    pub on: bool,
    pub states: Vec<MetaState>,
    /// Every rule, by state.
    pub rules: Vec<MetaRule>,
    /// Whole seconds in the current state.
    pub seconds: Option<u32>,
    /// The last state change in words.
    pub last_change: Option<String>,
    /// Read before it runs: what the meta does and what this server allows of it.
    pub report: Vec<String>,
    /// Why it can't run or doesn't read.
    pub error: Option<String>,
    /// The chosen file changed on disk since it was read.
    pub changed: bool,
    /// The metas folder.
    pub folder: Option<PathBuf>,
    /// The meta open for editing, as RynthCore's Meta panel reads it.
    pub edit: Option<MetaEditView>,
}

/// One meta rule as the Meta panel sees it, RynthCore's `MetaRuleDto`. The condition and action are
/// RynthAi's enum numbers, and an All, Any or Not keeps its parts in `children` while a Do All keeps
/// its steps in `action_children`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaRuleDto {
    pub state: String,
    /// RynthAi's condition number, from 0 for Never to 35 for No Kills Within Minutes.
    pub condition: i32,
    pub condition_data: String,
    /// RynthAi's action number, from 0 for None to 15 for Destroy All Views.
    pub action: i32,
    pub action_data: String,
    /// The parts of an All, Any or Not.
    pub children: Vec<MetaRuleDto>,
    /// The steps of a Do All.
    pub action_children: Vec<MetaRuleDto>,
    pub enabled: bool,
    /// A name to find a top-level rule by, or empty for none. RynthAi saves it in the .af file as a
    /// "~~ @name" line.
    pub name: String,
    /// How long ago it last ran in milliseconds, 99999 when it has not.
    pub last_fired_ms: i64,
}

impl Default for MetaRuleDto {
    fn default() -> Self {
        Self {
            state: "Default".to_owned(),
            condition: 0,
            condition_data: String::new(),
            action: 0,
            action_data: String::new(),
            children: Vec::new(),
            action_children: Vec::new(),
            enabled: true,
            name: String::new(),
            last_fired_ms: 99999,
        }
    }
}

/// A result the panel shows by its number, RynthAi's `applyResult` and `saveResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaResult {
    /// Counts results, 0 before the first this session.
    pub seq: i64,
    pub ok: bool,
    pub text: String,
    /// The file it wrote or meant to write.
    pub path: String,
}

/// The meta open for editing, RynthAi's meta snapshot (`BuildMetaJson`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaEditView {
    /// Meta Debug.
    pub debug: bool,
    pub current_state: String,
    /// The meta's file, its whole path, or empty.
    pub current_path: String,
    /// Every rule in the meta's own order, the order the commands number them by.
    pub rules: Vec<MetaRuleDto>,
    /// The picker's files: the file and what the picker shows, no meta first.
    pub files: Vec<(String, String)>,
    /// The states the rules name, and Default, in name order.
    pub states: Vec<String>,
    /// The routes folder's routes.
    pub nav_files: Vec<String>,
    /// The routes the meta carries inside it.
    pub embedded_nav_keys: Vec<String>,
    /// The rules as RynthAi writes them to the .af file.
    pub source_text: String,
    pub apply: MetaResult,
    pub save: MetaResult,
    /// Whole seconds in the current state.
    pub seconds_in_state: u32,
    /// The watchdog when one is set, with its state and whole seconds left.
    pub watchdog: Option<(String, u32)>,
    /// The landcell the character stands in, for Set current.
    pub cell: Option<u32>,
    /// The Meta Manager.
    pub schedule: Option<MetaScheduleView>,
}

/// The Meta Manager as the Schedule view reads it, RynthAi's snapshot `schedule` part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaScheduleView {
    pub enabled: bool,
    pub poll_minutes: i32,
    pub max_wait_seconds: i32,
    pub min_gap_seconds: i32,
    pub allow_while_stopped: bool,
    pub polling: bool,
    pub server_disabled: bool,
    pub have_quest_list: bool,
    pub quest_count: i32,
    pub last_poll_ms: Option<i64>,
    pub last_switch: String,
    pub last_switch_ms: Option<i64>,
    pub first_match: Option<usize>,
    /// The wall time the view was made at, in Unix milliseconds.
    pub now_ms: i64,
    pub rules: Vec<MetaScheduleRule>,
}

/// One rule of the Meta Manager's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaScheduleRule {
    pub enabled: bool,
    /// RynthAi's trigger number: 0 quest ready, 1 after minutes on a meta, 2 every so many
    /// minutes, 3 a countdown.
    pub trigger: i32,
    pub quest: String,
    /// Minutes, as typed.
    pub minutes: String,
    pub meta: String,
    pub only_on_meta: String,
    pub repeat: bool,
    pub fired: bool,
    pub countdown_ends_ms: Option<i64>,
    pub fire_count: i32,
    pub last_fired_ms: Option<i64>,
    /// When it is due in Unix milliseconds. `None` when it is not known, `Some(-1)` never.
    pub due_ms: Option<i64>,
    pub state: String,
}

/// What the player asked of the meta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaRequest {
    /// Choose the meta in this file of the folder.
    Choose(String),
    Switch(bool),
    /// Read the folder again, and the chosen meta.
    Reload,
    OpenFolder,
    /// To this state.
    GoTo(String),
    /// A command of the Meta panel's.
    Cmd(MetaCmd),
    /// A command of the Schedule view's, RynthAi's `mm_*` ops.
    Schedule(MetaScheduleCmd),
}

/// A command of the Meta panel's, RynthCore's `MetaCommand` ops. Rules are numbered by their place
/// in [`MetaEditView::rules`] from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaCmd {
    SetDebug(bool),
    SetState(String),
    /// Load this file of the folder, or no meta when it is empty.
    LoadFile(String),
    /// Save As this file name in the folder.
    SaveFile(String),
    SetSource(String),
    AddRule(MetaRuleDto),
    /// `keep_name`: the edit carries no name, so the rule keeps its own.
    UpdateRule {
        index: usize,
        rule: MetaRuleDto,
        keep_name: bool,
    },
    DeleteRule(usize),
    MoveUp(usize),
    MoveDown(usize),
    MoveRule {
        index: usize,
        up: bool,
    },
    DuplicateRule {
        index: usize,
        rule: MetaRuleDto,
        keep_name: bool,
    },
    SetRuleEnabled(usize, bool),
}

/// A command of the Schedule view's, RynthAi's `mm_*` ops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaScheduleCmd {
    Enabled(bool),
    PollMinutes(i32),
    MaxWait(i32),
    MinGap(i32),
    AllowStopped(bool),
    Add(MetaScheduleRule),
    Update(usize, MetaScheduleRule),
    Delete(usize),
    /// By this many places, -1 up and 1 down.
    Move(usize, i32),
    RuleEnabled(usize, bool),
    /// Start a countdown, of so many minutes when given, as typed.
    CountdownStart(usize, String),
    CountdownStop(usize),
    /// Start a rule over, or every rule when `None`.
    Reset(Option<usize>),
    PollNow,
}
