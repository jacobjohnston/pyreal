//! RynthOracle's settings, in its own `rynthoracle.json`. Values this client doesn't use are kept.

use serde_json::{json, Map, Value};

use crate::ai;
use crate::time;

/// The settings. The player's switches all start off, where RynthOracle starts some of them on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub hide_replies: bool,
    /// Look for a newer quest list once a day.
    pub check_list_daily: bool,
    pub last_list_check: Option<i64>,
    pub auto_void_window: bool,
    pub main_open: bool,
    pub timers_open: bool,
    /// The selected tab, by its name.
    pub tab: String,
    /// Say in chat when a tracked quest's timer comes up.
    pub alert_timers: bool,
    /// Say it for all the quests held.
    pub alert_all: bool,
    pub wiki_on: bool,
    pub wiki_daily: bool,
    pub guide_hide_done: bool,
    pub ai_on: bool,
    pub ai_url: String,
    pub ai_model: String,
    /// The file's values this client doesn't use, written back as they were.
    other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hide_replies: false,
            check_list_daily: false,
            last_list_check: None,
            auto_void_window: false,
            main_open: false,
            timers_open: false,
            tab: "Quests".into(),
            alert_timers: false,
            alert_all: false,
            wiki_on: false,
            wiki_daily: false,
            guide_hide_done: false,
            ai_on: false,
            ai_url: ai::DEFAULT_URL.into(),
            ai_model: ai::DEFAULT_MODEL.into(),
            other: Map::new(),
        }
    }
}

impl Settings {
    fn switches(&mut self) -> [(&'static str, &mut bool); 11] {
        [
            ("hideOwnQuestReplies", &mut self.hide_replies),
            ("checkQuestListDaily", &mut self.check_list_daily),
            ("autoShowVoidWindow", &mut self.auto_void_window),
            ("mainWindowOpen", &mut self.main_open),
            ("questTimersOpen", &mut self.timers_open),
            ("alertTimers", &mut self.alert_timers),
            ("alertAllTimers", &mut self.alert_all),
            ("wikiFeedOn", &mut self.wiki_on),
            ("wikiFeedDaily", &mut self.wiki_daily),
            ("guideHideDone", &mut self.guide_hide_done),
            ("askAiOn", &mut self.ai_on),
        ]
    }

    fn words(&mut self) -> [(&'static str, &mut String); 3] {
        [
            ("tabName", &mut self.tab),
            ("askAiBaseUrl", &mut self.ai_url),
            ("askAiModel", &mut self.ai_model),
        ]
    }

    /// The settings a file holds; a value it lacks, or a file that can't be read, starts as new.
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        let Ok(Value::Object(mut root)) = serde_json::from_str(text) else {
            return out;
        };
        for (name, slot) in out.switches() {
            if let Some(v) = root.remove(name).as_ref().and_then(Value::as_bool) {
                *slot = v;
            }
        }
        // Pyreal reads the quests at login itself. A file with this holds RynthOracle's starting
        // values, not the player's choices.
        if root.remove("readQuestsAtLogin").is_some() {
            out.hide_replies = false;
            out.check_list_daily = false;
            out.auto_void_window = false;
            out.alert_timers = false;
            out.alert_all = false;
            // Turning the feed on promised a daily read.
            out.wiki_daily &= out.wiki_on;
        }
        for (name, slot) in out.words() {
            if let Some(v) = root.remove(name).as_ref().and_then(Value::as_str) {
                *slot = v.into();
            }
        }
        out.last_list_check = root
            .remove("lastQuestListCheck")
            .as_ref()
            .and_then(Value::as_str)
            .and_then(time::from_iso);
        out.other = root;
        out
    }

    pub fn to_json(&self) -> String {
        let mut all = self.clone();
        let mut root = Map::new();
        for (name, v) in all.switches() {
            root.insert(name.into(), json!(*v));
        }
        for (name, v) in all.words() {
            root.insert(name.into(), json!(*v));
        }
        let checked = self
            .last_list_check
            .map_or_else(|| "0001-01-01T00:00:00Z".into(), time::iso);
        root.insert("lastQuestListCheck".into(), json!(checked));
        root.extend(self.other.clone());
        format!("{:#}\n", Value::Object(root))
    }
}
