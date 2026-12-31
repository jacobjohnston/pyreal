//! A quest guide: wiki quests with their summary, their walkthrough as steps, their loot and their
//! rewards, with the wiki's kill tasks, society quests and contracts. Kept as RynthSuite's JSON.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::time;

const SCHEMA: i64 = 1;
const DAY: i64 = 86_400;
/// 26 hours, for the wiki's "about a day".
const DAILY: i64 = 26 * 3600;

/// One walkthrough step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    /// The tips under it.
    pub notes: Vec<String>,
    /// Written "28.5S, 90.9W".
    pub coords: Vec<String>,
    /// The quest flags it gives, as the wiki writes them.
    pub stamps: Vec<String>,
    /// The items it names.
    pub items: Vec<String>,
}

/// One quest of a guide.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuideQuest {
    pub title: String,
    pub url: String,
    /// The page's revision; 0 is not known.
    pub rev: i64,
    pub level: String,
    pub recommended_level: String,
    pub kind: String,
    /// The summary box's "Kill Task", as written.
    pub kill_task: String,
    pub starts_with: String,
    pub starts_at: String,
    /// The repeat timer as the wiki writes it.
    pub repeat: String,
    /// In seconds: 0 is one time, -1 is words that weren't understood.
    pub repeat_secs: i64,
    pub time: String,
    pub society_rank: String,
    pub categories: Vec<String>,
    pub overview: String,
    pub steps: Vec<Step>,
    /// Stamps no step could be tied to.
    pub extra_stamps: Vec<String>,
    /// Items to pick up on the way.
    pub loot: Vec<String>,
    pub rewards: Vec<String>,
}

static KILL_COUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:kill|slay|hunt|defeat|destroy)\s+(?:a\s+total\s+of\s+)?(?P<n>\d{1,5})\b")
        .expect("a fixed pattern")
});
static KILL_WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)kill ?task|kill:").expect("a fixed pattern"));

impl GuideQuest {
    /// The quest's stamps, steps first, each once.
    pub fn stamps(&self) -> Vec<&str> {
        let mut seen = HashSet::new();
        self.steps
            .iter()
            .flat_map(|s| &s.stamps)
            .chain(&self.extra_stamps)
            .filter(|s| seen.insert(stamp_key(s)))
            .map(String::as_str)
            .collect()
    }

    pub fn is_daily(&self) -> bool {
        self.repeat_secs > 0 && self.repeat_secs <= DAILY
    }

    /// Repeats in more than a day, up to about a month.
    pub fn is_weekly(&self) -> bool {
        self.repeat_secs > DAILY && self.repeat_secs <= 31 * DAY
    }

    /// No repeat timer given: a story quest.
    pub fn is_one_time(&self) -> bool {
        self.repeat_secs == 0
    }

    /// Its own page calls it a kill task: the summary box, or the title when the box doesn't say.
    fn is_kill_task_page(&self) -> bool {
        let says = self.kill_task.trim().to_lowercase();
        if !says.is_empty() {
            return says.starts_with(['y', 't']);
        }
        let title = self.title.to_lowercase();
        title.contains("kill task") || title.contains("killtask") || title.starts_with("kill:")
    }

    /// How many kills the walkthrough asks for; 0 when it doesn't say.
    pub fn kill_target(&self) -> i32 {
        self.steps
            .iter()
            .filter_map(|s| KILL_COUNT.captures(&s.text)?["n"].parse().ok())
            .find(|n| *n > 0)
            .unwrap_or(0)
    }

    /// The creature a kill task names: "Drudge Lurker Kill Task" is "drudgelurker".
    pub fn kill_creature(&self) -> String {
        kill_key(&KILL_WORDS.replace_all(&self.title, " "))
    }
}

/// A creature's name as a key, with a plural "s" dropped.
pub(crate) fn kill_key(name: &str) -> String {
    let mut key = stamp_key(name);
    if key.len() > 4 && key.ends_with('s') {
        key.pop();
    }
    key
}

/// The item that starts or repeats a quest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contract {
    pub title: String,
    pub name: String,
    pub url: String,
    pub rev: i64,
    pub description: String,
    pub level: String,
    /// Where it comes from, in the page's words.
    pub source: String,
    /// Who it comes from.
    pub npc: String,
    pub quests: Vec<String>,
}

/// A stamp's letters and digits in lower case: "Shiny_Red_Stone" and "Shiny Red Stone" are one.
pub fn stamp_key(stamp: &str) -> String {
    stamp
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

static QUALIFIER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?P<stamp>\S+)\s+",
        r"(?:(?:on|after|when|at|for|per|if|once|each|every|until|then|from)\b|\().*$"
    ))
    .expect("a fixed pattern")
});

/// A stamp as a page writes it, cut to the flag: "KillTaskFoo_0101 on first completion" is the flag.
pub fn clean_stamp(stamp: &str) -> String {
    let s = stamp.trim();
    let s = stamp_from_chat(s).unwrap_or(s);
    let s = QUALIFIER
        .captures(s)
        .and_then(|m| m.name("stamp"))
        .map_or(s, |m| m.as_str());
    s.trim_end_matches(['!', '.', ',', ';', ':', ' ']).into()
}

/// The stamp in a "You've stamped X!" line.
pub fn stamp_from_chat(line: &str) -> Option<&str> {
    const LEAD: &str = "you've stamped ";
    let at = line.to_ascii_lowercase().find(LEAD)?;
    let rest = line[at + LEAD.len()..]
        .trim()
        .trim_end_matches(['!', '.', ' ']);
    (!rest.is_empty() && rest.len() <= 120).then_some(rest)
}

/// Adds a stamp unless one like it is there.
pub(crate) fn push_stamp(list: &mut Vec<String>, stamp: &str) {
    let s = clean_stamp(stamp);
    if !s.is_empty() && !list.iter().any(|x| stamp_key(x) == stamp_key(&s)) {
        list.push(s);
    }
}

/// A whole guide, with where it came from and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guide {
    /// The page reader that made it: an older one's guide is read again whole.
    pub reader: i64,
    /// The site it was read from.
    pub source: String,
    pub updated: Option<i64>,
    pub quests: Vec<GuideQuest>,
    /// The wiki's kill task list, by page title.
    pub kill_tasks: Vec<String>,
    /// Society quests: a title in lower case, to the title and its rank.
    pub society: BTreeMap<String, (String, String)>,
    pub contracts: Vec<Contract>,
}

impl Default for Guide {
    fn default() -> Self {
        Self {
            reader: 1,
            source: String::new(),
            updated: None,
            quests: Vec::new(),
            kill_tasks: Vec::new(),
            society: BTreeMap::new(),
            contracts: Vec::new(),
        }
    }
}

impl Guide {
    pub fn is_empty(&self) -> bool {
        self.quests.is_empty() && self.contracts.is_empty()
    }

    /// The rank a quest is for: its own page's, else its society category's.
    pub fn society_rank<'a>(&'a self, q: &'a GuideQuest) -> &'a str {
        if !q.society_rank.is_empty() {
            return &q.society_rank;
        }
        self.society
            .get(&q.title.to_lowercase())
            .map_or("", |(_, rank)| rank)
    }

    pub fn is_kill_task(&self, q: &GuideQuest) -> bool {
        q.is_kill_task_page()
            || self
                .kill_tasks
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&q.title))
    }

    pub fn find(&self, title: &str) -> Option<&GuideQuest> {
        self.quests
            .iter()
            .find(|q| q.title.eq_ignore_ascii_case(title))
    }

    pub fn to_json(&self) -> String {
        let quests: Vec<Value> = self.quests.iter().map(quest_json).collect();
        let mut root = Map::new();
        root.insert("schema".into(), json!(SCHEMA));
        root.insert("reader".into(), json!(self.reader));
        root.insert("source".into(), json!(self.source));
        root.insert(
            "updated".into(),
            json!(self.updated.map(time::iso).unwrap_or_default()),
        );
        root.insert("quests".into(), quests.into());
        list(&mut root, "killTasks", &self.kill_tasks);
        if !self.society.is_empty() {
            let ranks: Map<String, Value> = self
                .society
                .values()
                .map(|(title, rank)| (title.clone(), json!(rank)))
                .collect();
            root.insert("society".into(), ranks.into());
        }
        if !self.contracts.is_empty() {
            let all: Vec<Value> = self.contracts.iter().map(contract_json).collect();
            root.insert("contracts".into(), all.into());
        }
        Value::Object(root).to_string()
    }

    /// A guide's file. One that isn't a guide reads as empty, and so does a missing field.
    pub fn parse(text: &str) -> Self {
        let mut g = Self::default();
        let Ok(root) = serde_json::from_str::<Value>(text) else {
            return g;
        };
        if !root.is_object() || !matches!(int(&root, "schema"), 0 | SCHEMA) {
            return g;
        }
        g.reader = int(&root, "reader").max(1);
        g.source = word(&root, "source");
        g.updated = time::from_iso(&word(&root, "updated"));
        g.quests = items(&root, "quests").iter().filter_map(quest).collect();
        g.kill_tasks = words(&root, "killTasks");
        if let Some(ranks) = root.get("society").and_then(Value::as_object) {
            for (title, rank) in ranks {
                if let Some(rank) = rank.as_str() {
                    g.society
                        .insert(title.to_lowercase(), (title.clone(), rank.into()));
                }
            }
        }
        g.contracts = items(&root, "contracts")
            .iter()
            .filter_map(contract)
            .collect();
        g
    }
}

/// A text left out when it is empty.
fn opt(o: &mut Map<String, Value>, name: &str, text: &str) {
    if !text.is_empty() {
        o.insert(name.into(), json!(text));
    }
}

fn list(o: &mut Map<String, Value>, name: &str, all: &[String]) {
    if !all.is_empty() {
        o.insert(name.into(), json!(all));
    }
}

fn quest_json(q: &GuideQuest) -> Value {
    let mut o = Map::new();
    o.insert("title".into(), json!(q.title));
    opt(&mut o, "url", &q.url);
    if q.rev != 0 {
        o.insert("rev".into(), json!(q.rev));
    }
    opt(&mut o, "level", &q.level);
    opt(&mut o, "recLevel", &q.recommended_level);
    opt(&mut o, "type", &q.kind);
    opt(&mut o, "killTask", &q.kill_task);
    opt(&mut o, "startsWith", &q.starts_with);
    opt(&mut o, "startsAt", &q.starts_at);
    opt(&mut o, "repeat", &q.repeat);
    if q.repeat_secs != 0 {
        o.insert("repeatSec".into(), json!(q.repeat_secs));
    }
    opt(&mut o, "time", &q.time);
    opt(&mut o, "societyRank", &q.society_rank);
    list(&mut o, "categories", &q.categories);
    opt(&mut o, "overview", &q.overview);
    if !q.steps.is_empty() {
        let steps: Vec<Value> = q
            .steps
            .iter()
            .map(|s| {
                let mut o = Map::new();
                o.insert("text".into(), json!(s.text));
                list(&mut o, "notes", &s.notes);
                list(&mut o, "coords", &s.coords);
                list(&mut o, "stamps", &s.stamps);
                list(&mut o, "items", &s.items);
                Value::Object(o)
            })
            .collect();
        o.insert("steps".into(), steps.into());
    }
    list(&mut o, "extraStamps", &q.extra_stamps);
    list(&mut o, "loot", &q.loot);
    list(&mut o, "rewards", &q.rewards);
    Value::Object(o)
}

fn contract_json(c: &Contract) -> Value {
    let mut o = Map::new();
    o.insert("title".into(), json!(c.title));
    if c.name != c.title {
        opt(&mut o, "name", &c.name);
    }
    opt(&mut o, "url", &c.url);
    if c.rev != 0 {
        o.insert("rev".into(), json!(c.rev));
    }
    opt(&mut o, "description", &c.description);
    opt(&mut o, "level", &c.level);
    opt(&mut o, "where", &c.source);
    opt(&mut o, "npc", &c.npc);
    list(&mut o, "quests", &c.quests);
    Value::Object(o)
}

fn word(o: &Value, name: &str) -> String {
    o.get(name).and_then(Value::as_str).unwrap_or("").into()
}

fn int(o: &Value, name: &str) -> i64 {
    o.get(name).and_then(Value::as_i64).unwrap_or(0)
}

fn items<'a>(o: &'a Value, name: &str) -> &'a [Value] {
    o.get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn words(o: &Value, name: &str) -> Vec<String> {
    items(o, name)
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn stamps(o: &Value, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for s in words(o, name) {
        push_stamp(&mut out, &s);
    }
    out
}

fn quest(e: &Value) -> Option<GuideQuest> {
    let title = word(e, "title");
    (!title.is_empty()).then(|| GuideQuest {
        title,
        url: word(e, "url"),
        rev: int(e, "rev"),
        level: word(e, "level"),
        recommended_level: word(e, "recLevel"),
        kind: word(e, "type"),
        kill_task: word(e, "killTask"),
        starts_with: word(e, "startsWith"),
        starts_at: word(e, "startsAt"),
        repeat: word(e, "repeat"),
        repeat_secs: int(e, "repeatSec"),
        time: word(e, "time"),
        society_rank: word(e, "societyRank"),
        categories: words(e, "categories"),
        overview: word(e, "overview"),
        steps: items(e, "steps")
            .iter()
            .filter(|s| s.is_object())
            .map(|s| Step {
                text: word(s, "text"),
                notes: words(s, "notes"),
                coords: words(s, "coords"),
                stamps: stamps(s, "stamps"),
                items: words(s, "items"),
            })
            .collect(),
        extra_stamps: stamps(e, "extraStamps"),
        loot: words(e, "loot"),
        rewards: words(e, "rewards"),
    })
}

fn contract(e: &Value) -> Option<Contract> {
    let title = word(e, "title");
    let name = word(e, "name");
    (!title.is_empty()).then(|| Contract {
        name: if name.is_empty() { title.clone() } else { name },
        title,
        url: word(e, "url"),
        rev: int(e, "rev"),
        description: word(e, "description"),
        level: word(e, "level"),
        source: word(e, "where"),
        npc: word(e, "npc"),
        quests: words(e, "quests"),
    })
}
