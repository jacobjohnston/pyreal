//! RynthSort's own file: `RynthSort/characters/<server>_<character>.json` in the suite folder,
//! read in its versions 1 to 3 and written in version 3, so the same rules serve RynthSuite and
//! Pyreal. A character with no file starts from the older RynthSort script's, when it has one.

use std::path::{Path, PathBuf};

use pyreal_automation::rynth_sort::data::MAX_COLLAPSED;
use pyreal_automation::rynth_sort::kinds::{self, Class};
use pyreal_automation::rynth_sort::rules::{clean, MAX_PACK, MAX_RULES};
use pyreal_automation::rynth_sort::{JobKind, PackJob, SortData, SortRule};
use pyreal_client_runtime::platform::files as disk;
use serde_json::{json, Map, Value};

use crate::automation::files::layout::{write_file, MAX_BYTES};

/// The longest note of what a rule's pack was.
const MAX_NOTE: usize = 96;

/// One character's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    pub own: PathBuf,
    /// The older script's file.
    pub script: PathBuf,
}

/// A character's rules as read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loaded {
    pub data: SortData,
    /// Why its file could not be read; it is kept as `.bak` at the next save.
    pub problem: Option<String>,
    /// The rules were just taken over from the older script.
    pub imported: bool,
}

impl Store {
    #[must_use]
    pub fn new(suite: &Path, server: &str, character: &str) -> Self {
        let file = format!("{}.json", file_stem(server, character));
        let at = |root: PathBuf| root.join("characters").join(&file);
        Self {
            own: at(suite.join("RynthSort")),
            script: at(suite.join("RynthLua").join("Data").join("RynthSort")),
        }
    }

    /// The character's own file, else the script's, else no rules.
    #[must_use]
    pub fn load(&self) -> Loaded {
        if disk::exists(&self.own) {
            return match read(&self.own) {
                Ok(mut data) => {
                    if !data.packs_fixed && !data.imported_from.is_empty() {
                        data.script_rules =
                            read(Path::new(&data.imported_from)).ok().map(|d| d.rules);
                    }
                    Loaded {
                        data,
                        ..Loaded::default()
                    }
                }
                Err(why) => Loaded {
                    problem: Some(why),
                    ..Loaded::default()
                },
            };
        }
        if !disk::exists(&self.script) {
            return Loaded::default();
        }
        match read(&self.script) {
            Ok(mut data) => {
                data.imported_from = self.script.display().to_string();
                data.packs_fixed = false;
                data.script_rules = Some(data.rules.clone());
                // The rules just taken over are shown.
                data.settings.window_open = true;
                Loaded {
                    data,
                    problem: None,
                    imported: true,
                }
            }
            Err(why) => Loaded {
                problem: Some(why),
                ..Loaded::default()
            },
        }
    }

    /// Writes the file, the old one kept as `.bak` first for `backup`.
    ///
    /// # Errors
    /// The file could not be written.
    pub fn save(&self, data: &SortData, backup: bool) -> Result<(), String> {
        if backup {
            if let Ok(old) = disk::read(&self.own) {
                let mut name = self.own.clone().into_os_string();
                name.push(".bak");
                write_file(Path::new(&name), &old)?;
            }
        }
        write_file(&self.own, text_of(data).as_bytes())
    }
}

fn read(path: &Path) -> Result<SortData, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = disk::read(path).map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("{name}: the file is too large"));
    }
    parse(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("{name}: {e}"))
}

/// The text with its comments and trailing commas out, which the file may have.
fn plain_json(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    // Where a comma stands that only white space has followed.
    let mut comma = None;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                comma = None;
                out.push(c);
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    if s == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut was = ' ';
                for s in chars.by_ref() {
                    if was == '*' && s == '/' {
                        break;
                    }
                    was = s;
                }
                out.push(' ');
            }
            ',' => {
                comma = Some(out.len());
                out.push(c);
            }
            c if c.is_whitespace() => out.push(c),
            c => {
                if let (']' | '}', Some(at)) = (c, comma) {
                    out.replace_range(at..=at, " ");
                }
                comma = None;
                out.push(c);
            }
        }
    }
    out
}

/// What the file's text holds; anything missing or odd keeps its default.
///
/// # Errors
/// It is not a JSON object.
pub fn parse(text: &str) -> Result<SortData, String> {
    let root: Value = serde_json::from_str(&plain_json(text)).map_err(|e| e.to_string())?;
    let Value::Object(root) = root else {
        return Err("the file isn't a JSON object".to_owned());
    };
    // The script wrote an empty list as `{}`, which is no rules too.
    let mut d = SortData {
        rules: list(&root, "rules")
            .iter()
            .filter_map(rule)
            .take(MAX_RULES)
            .collect(),
        ..SortData::default()
    };
    if let Some(Value::Object(s)) = root.get("settings") {
        settings(s, &mut d);
    }
    d.jobs = list(&root, "jobs")
        .iter()
        .filter_map(job)
        .take(MAX_PACK)
        .collect();
    d.imported_from = string(&root, "importedFrom").to_owned();
    d.packs_fixed = flag(&root, "packsFixed", false);
    Ok(d)
}

fn settings(s: &Map<String, Value>, d: &mut SortData) {
    let st = &mut d.settings;
    let count =
        |key: &str, now: u32| u32::try_from(int(s, key, i64::from(now)).max(0)).unwrap_or(u32::MAX);
    st.auto = flag(s, "auto", st.auto);
    st.settle_secs = count("settleSec", st.settle_secs);
    st.gap_ms = count("gapMs", st.gap_ms);
    st.sort_in_combat = flag(s, "sortInCombat", st.sort_in_combat);
    st.order_in_packs = flag(s, "orderInPacks", st.order_in_packs);
    st.kind_first = flag(s, "orderKindFirst", st.kind_first);
    st.window_open = flag(s, "windowOpen", st.window_open);
    st.hold_mins = count("holdMin", st.hold_mins);
    st.handy_front = flag(s, "handyFront", false);
    st.main_collapsed = flag(s, "mainCollapsed", false);
    for id in list(s, "collapsed").iter().filter_map(object_id) {
        st.set_collapsed(id, true);
    }
    if matches!(s.get("handyClasses"), Some(Value::Array(_))) {
        st.handy.classes.clear();
        for c in list(s, "handyClasses").iter().filter_map(class) {
            st.handy.add_class(c);
        }
    }
    if matches!(s.get("handyNames"), Some(Value::Array(_))) {
        st.handy.names.clear();
        for n in list(s, "handyNames").iter().filter_map(Value::as_str) {
            st.handy.add_name(n);
        }
    }
    st.clamp();
}

/// A rule: lists of kinds and names, or the one test the earlier versions had.
fn rule(v: &Value) -> Option<SortRule> {
    let o = v.as_object()?;
    let mut r = SortRule::new(pack_number(o));
    r.on = flag(o, "on", true);
    r.pack_id = o.get("packId").and_then(object_id).unwrap_or(0);
    r.pack_note = string(o, "packNote").chars().take(MAX_NOTE).collect();
    let listed = |key: &str| matches!(o.get(key), Some(Value::Array(_)));
    if listed("classes") || listed("names") {
        for c in list(o, "classes").iter().filter_map(class) {
            r.add_class(c);
        }
        for n in list(o, "names").iter().filter_map(Value::as_str) {
            r.add_name(n);
        }
    } else if string(o, "kind").eq_ignore_ascii_case("name") {
        r.add_name(string(o, "text"));
    } else {
        let c = o.get("class").and_then(class);
        r.add_class(c.unwrap_or(kinds::SPELL_COMPONENT));
    }
    Some(r)
}

fn job(v: &Value) -> Option<PackJob> {
    let o = v.as_object()?;
    let kind = JobKind::parse(string(o, "job"))?;
    Some(PackJob {
        kind,
        pack_id: o.get("packId").and_then(object_id).unwrap_or(0),
        pack: pack_number(o),
        mule: if kind == JobKind::Mule {
            clean(string(o, "mule"))
        } else {
            String::new()
        },
    })
}

fn pack_number(o: &Map<String, Value>) -> usize {
    usize::try_from(int(o, "pack", 1).max(1))
        .unwrap_or(MAX_PACK)
        .min(MAX_PACK)
}

fn list<'a>(o: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    o.get(key).and_then(Value::as_array).map_or(&[], |a| a)
}

fn string<'a>(o: &'a Map<String, Value>, key: &str) -> &'a str {
    o.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn flag(o: &Map<String, Value>, key: &str, or: bool) -> bool {
    o.get(key).and_then(Value::as_bool).unwrap_or(or)
}

/// A number, which the script wrote as `5.0`.
#[allow(clippy::cast_possible_truncation)]
fn number(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        v.as_f64()
            .filter(|f| f.abs() < 1e15)
            .map(|f| f.round() as i64)
    })
}

fn int(o: &Map<String, Value>, key: &str, or: i64) -> i64 {
    o.get(key).and_then(number).unwrap_or(or)
}

fn object_id(v: &Value) -> Option<u32> {
    u32::try_from(number(v)?).ok().filter(|id| *id != 0)
}

fn class(v: &Value) -> Option<Class> {
    Class::try_from(number(v)?).ok().filter(|c| *c <= 1000)
}

/// The file's text. Each rule also has its first test in the earlier versions' keys, for a
/// RynthSort that reads only those.
#[must_use]
pub fn text_of(d: &SortData) -> String {
    let rules: Vec<Value> = d
        .rules
        .iter()
        .map(|r| {
            let by_name = r.classes.is_empty();
            let mut o = json!({
                "on": r.on,
                "classes": r.classes,
                "names": r.names,
                "kind": if by_name { "name" } else { "class" },
                "class": r.classes.first().copied().unwrap_or(kinds::SPELL_COMPONENT),
                "text": r.names.first().filter(|_| by_name).map_or("", String::as_str),
                "pack": r.pack,
            });
            if r.pack_id != 0 {
                o["packId"] = r.pack_id.into();
            }
            if !r.pack_note.is_empty() {
                o["packNote"] = r.pack_note.as_str().into();
            }
            o
        })
        .collect();
    let s = &d.settings;
    let folded = &s.collapsed[s.collapsed.len().saturating_sub(MAX_COLLAPSED)..];
    let mut root = json!({
        "version": 3,
        "rules": rules,
        "settings": {
            "auto": s.auto,
            "settleSec": s.settle_secs,
            "gapMs": s.gap_ms,
            "sortInCombat": s.sort_in_combat,
            "orderInPacks": s.order_in_packs,
            "orderKindFirst": s.kind_first,
            "windowOpen": s.window_open,
            "holdMin": s.hold_mins,
            "handyFront": s.handy_front,
            "handyClasses": s.handy.classes,
            "handyNames": s.handy.names,
            "mainCollapsed": s.main_collapsed,
            "collapsed": folded,
        },
        "packsFixed": d.packs_fixed,
    });
    if !d.jobs.is_empty() {
        let jobs = d.jobs.iter().map(|j| {
            let mut o = json!({ "job": j.kind.key(), "pack": j.pack });
            if j.pack_id != 0 {
                o["packId"] = j.pack_id.into();
            }
            if !j.mule.is_empty() {
                o["mule"] = j.mule.as_str().into();
            }
            o
        });
        root["jobs"] = jobs.collect::<Vec<_>>().into();
    }
    if !d.imported_from.is_empty() {
        root["importedFrom"] = d.imported_from.as_str().into();
    }
    let mut text = serde_json::to_string_pretty(&root).unwrap_or_default();
    text.push('\n');
    text
}

/// `server_character` as RynthSort names the file, on Windows and off it alike.
#[must_use]
pub fn file_stem(server: &str, character: &str) -> String {
    let joined = format!("{server}_{character}");
    let name: String = joined
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let ends = ['.', ' '];
    let name: String = name.trim_end_matches(ends).chars().take(80).collect();
    let mut name = name.trim_end_matches(ends).to_owned();
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p)
            .is_some_and(|n| n.len() == 1 && n != "0" && n.bytes().all(|b| b.is_ascii_digit()))
    });
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str());
    if name.is_empty() || numbered || device {
        name.insert(0, '_');
    }
    name
}
