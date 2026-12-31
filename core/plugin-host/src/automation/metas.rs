//! Metas: the `.met` and `.af` files in the server's `Meta/` folder, the one the character chose, the
//! client's own runner that plays it (`pyreal.metas_runner`, loaded as the built-in package
//! [`RUNNER`]), and what the Metas tab shows of it: a report read before it runs, its states, and
//! the current state's rules in words with what each reads now.
//!
//! The meta follows automation: it is checked only while its switch is on and the run is not
//! paused or stopped. Its switch is the engine's ([`pyreal_automation::Automation::set_meta`]).

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use pyreal_plugin_api::Value;

use crate::package::Package;

/// The built-in package that runs the chosen meta.
pub const RUNNER: &str = "pyreal.metas";

/// The most bytes a meta file read here may hold.
pub const MAX_BYTES: usize = 8 << 20;

/// The runner's package: its manifest and a main that loads the runner library.
#[must_use]
pub fn runner_package() -> Package {
    let manifest = format!(
        "id = \"{RUNNER}\"\nname = \"Metas\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"auto.buff\" = \"metas\"\n\"auto.combat\" = \"metas\"\n\
         \"auto.heal\" = \"metas\"\n\"auto.nav\" = \"metas\"\n\"auto.loot\" = \"metas\"\n\
         \"auto.craft\" = \"metas\"\n\"auto.support\" = \"metas\"\n\"auto.vendor\" = \"metas\"\n"
    );
    Package {
        origin: RUNNER.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            (
                "main.lua".to_owned(),
                b"require(\"pyreal.metas_runner\")\n".to_vec(),
            ),
        ]
        .into(),
    }
}

/// Whether `file` is a meta by its name.
#[must_use]
pub fn is_meta_file(file: &str) -> bool {
    let l = file.to_ascii_lowercase();
    l.ends_with(".met") || l.ends_with(".af")
}

/// A meta's name: its file name without `.met` or `.af`.
#[must_use]
pub fn name_of(file: &str) -> &str {
    let l = file.to_ascii_lowercase();
    if l.ends_with(".met") {
        &file[..file.len() - 4]
    } else if l.ends_with(".af") {
        &file[..file.len() - 3]
    } else {
        file
    }
}

/// A meta's text, read: a `.met` or Metaf text, into the same form.
///
/// # Errors
/// Why it does not read.
pub fn parse(text: &str) -> Result<Value, String> {
    if super::files::metaf::is_metaf(text) {
        super::files::metaf::parse(text)
    } else {
        crate::metfile::parse(text)
    }
}

/// One meta file in the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaFile {
    pub file: String,
    pub name: String,
    pub states: usize,
    /// Why it does not read, if it doesn't.
    pub error: Option<String>,
}

/// The meta files in `dir`, by name.
#[must_use]
pub fn list(dir: &Path) -> Vec<MetaFile> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<MetaFile> = rd
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|f| is_meta_file(f))
        .map(|file| {
            let (states, error) = match read(&dir.join(&file)).and_then(|t| parse(&t)) {
                Ok(v) => (states_of(&v).len(), None),
                Err(e) => (0, Some(e)),
            };
            MetaFile {
                name: name_of(&file).to_owned(),
                file,
                states,
                error,
            }
        })
        .collect();
    out.sort_by_key(|m| m.name.to_lowercase());
    out
}

/// A meta file's text, in UTF-8 or an older program's Latin-1.
///
/// # Errors
/// It can't be read, or is too large.
pub fn read(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("{} can't be read: {e}", path.display()))?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("{} is too large to be a meta.", path.display()));
    }
    Ok(super::loot_edit::decode(&bytes).0)
}

/// The meta of `files` called `name`, its file name with or without `.met` or `.af`, any case.
#[must_use]
pub fn find<'a>(files: &'a [MetaFile], name: &str) -> Option<&'a MetaFile> {
    let n = name.trim();
    files
        .iter()
        .find(|m| m.file.eq_ignore_ascii_case(n) || m.name.eq_ignore_ascii_case(n))
}

/// The rules of a parsed meta, in file order.
/// An embedded route's name as every reader cleans it (RynthAi's `EmbedNavName.Clean`): no
/// whitespace round it, and no brackets that wrap the whole name or have no partner, so
/// "[None]", "None]" and "[None" are all "None". Brackets inside a name (`Hive [East]`) stay.
#[must_use]
pub fn clean_route_name(name: &str) -> String {
    // Whether s[1..len-1] has no ']' before its '[' ("[a] [b]" is not unwrapped to "a] [b").
    fn balanced(inner: &str) -> bool {
        let mut depth = 0i32;
        for c in inner.chars() {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        depth == 0
    }
    let mut s = name.trim().to_owned();
    for _ in 0..4 {
        if s.is_empty() {
            break;
        }
        let (open, close) = (s.starts_with('['), s.ends_with(']'));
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

/// VirindiTank's name for a route with no file name, "[None]" in any case (RynthAi's
/// `EmbedNavName.IsNone`). A "[None]" route with points is still a route.
#[must_use]
pub fn is_no_route(name: &str) -> bool {
    clean_route_name(name).eq_ignore_ascii_case("None")
}

/// An older meta's route name made plain, as RynthAi's `EmbeddedNavRoute` tries it:
/// "nav0__MatronHive1_nav" is "MatronHive1".
#[must_use]
pub fn legacy_route_name(name: &str) -> String {
    let mut s = name;
    if let Some(rest) = s.strip_prefix("nav") {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let after = &rest[digits..];
        if digits > 0 && after.starts_with('_') {
            s = after.trim_start_matches('_');
        }
    }
    let s = if s.len() >= 4 && s[s.len() - 4..].eq_ignore_ascii_case("_nav") {
        &s[..s.len() - 4]
    } else {
        s
    };
    s.replace('_', " ").trim().to_owned()
}

/// The route file in `dir` for an Embedded Nav Route that names a route the meta does not carry
/// (RynthAi's fallback to `NavProfiles\<name>.nav`, and `MetaNavEmbedding.TryRead`): by its
/// clean name, then by its older name made plain. A name that leaves the folder, a file that
/// doesn't read or has no points is none.
fn route_file(dir: &Path, name: &str) -> Option<(Value, String)> {
    let clean = clean_route_name(name);
    let mut tries = vec![clean.clone()];
    let legacy = legacy_route_name(&clean);
    if !legacy.is_empty() && legacy != clean {
        tries.push(legacy);
    }
    tries.into_iter().find_map(|n| {
        if n.is_empty() || is_no_route(&n) || !super::files::stays_inside(&n) || n.contains("..") {
            return None;
        }
        let text = read(&dir.join(format!("{n}.nav"))).ok()?;
        let route = crate::navfile::parse(&text).ok()?;
        if route.get("warning").as_str().is_some() {
            return None;
        }
        let follow = route.get("kind").as_str() == Some("follow");
        let points = route.get("points").as_list().map_or(0, <[Value]>::len);
        (follow || points > 0).then_some((route, text))
    })
}

/// The Embedded Nav Routes of `meta` that carry no route filled, as RynthAi's `MetaManager`
/// runs them: from the routes folder `dir` by name (RynthAi's `EmbedMissing` on load); "Patrol"
/// with no file of that name becomes the dungeon patrol's `/ra dunnav-patrol` and "Camp" becomes
/// `/ra camp on`; "[None]" with no route is an empty route, which stops the route walked. What was
/// read from files, by name.
pub fn fill_routes(meta: &mut Value, dir: Option<&Path>) -> Vec<String> {
    fn action(a: &mut Value, dir: Option<&Path>, done: &mut Vec<String>) {
        let Value::Map(m) = a else { return };
        match m.get("kind").and_then(Value::as_str) {
            Some("multiple") => {
                if let Some(Value::List(items)) = m.get_mut("data") {
                    for x in items {
                        action(x, dir, done);
                    }
                }
            }
            Some("walk") => {
                let d = m.get("data").cloned().unwrap_or_default();
                if !d.get("route").is_nil() {
                    return;
                }
                let name = clean_route_name(d.get("name").as_str().unwrap_or_default());
                if let Some((route, text)) = dir.and_then(|dir| route_file(dir, &name)) {
                    done.push(name.clone());
                    m.insert(
                        "data".into(),
                        Value::map()
                            .with("name", name)
                            .with("route", route)
                            .with("text", text)
                            .with("from_file", true),
                    );
                } else if name.eq_ignore_ascii_case("Patrol") {
                    m.insert("kind".into(), "chat".into());
                    m.insert("data".into(), "/ra dunnav-patrol".into());
                } else if name.trim().eq_ignore_ascii_case("Camp") {
                    m.insert("kind".into(), "chat".into());
                    m.insert("data".into(), "/ra camp on".into());
                } else if is_no_route(&name) {
                    let empty = Value::map()
                        .with("kind", "once")
                        .with("points", Value::List(Vec::new()));
                    m.insert(
                        "data".into(),
                        Value::map().with("name", name).with("route", empty),
                    );
                }
            }
            _ => {}
        }
    }
    let mut done = Vec::new();
    if let Value::Map(m) = meta {
        if let Some(Value::List(rules)) = m.get_mut("rules") {
            for r in rules {
                if let Value::Map(r) = r {
                    if let Some(a) = r.get_mut("action") {
                        action(a, dir, &mut done);
                    }
                }
            }
        }
    }
    done.sort();
    done.dedup();
    done
}

fn rules(v: &Value) -> &[Value] {
    v.get("rules").as_list().unwrap_or_default()
}

/// The states of a parsed meta in the order the file first names them, each with its rules'
/// places in the file (from 1). A state only an action names has none. Case is ignored, a state
/// called as its first rule spells it.
#[must_use]
pub fn states_of(v: &Value) -> Vec<(String, Vec<usize>)> {
    let state = |r: &Value| r.get("state").as_str().unwrap_or("Default").to_owned();
    let mut spelled: BTreeMap<String, String> = BTreeMap::new();
    for s in rules(v).iter().map(state) {
        spelled.entry(s.to_ascii_lowercase()).or_insert(s);
    }
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    let mut at = |s: &str| -> usize {
        let s = spelled
            .get(&s.to_ascii_lowercase())
            .map_or(s, String::as_str);
        if let Some(i) = out.iter().position(|(n, _)| n.eq_ignore_ascii_case(s)) {
            i
        } else {
            out.push((s.to_owned(), Vec::new()));
            out.len() - 1
        }
    };
    let mut named = Vec::new();
    for (i, r) in rules(v).iter().enumerate() {
        let k = at(&state(r));
        named.push((k, i + 1));
        targets(r.get("action"), &mut |t| {
            if !t.is_empty() {
                at(t);
            }
        });
    }
    for (k, i) in named {
        out[k].1.push(i);
    }
    out
}

/// The states an action sends the meta to.
fn targets(a: &Value, f: &mut dyn FnMut(&str)) {
    let d = a.get("data");
    match a.get("kind").as_str().unwrap_or_default() {
        "set_state" => {
            if let Some(s) = d.as_str() {
                f(s);
            }
        }
        "call_state" => {
            for k in ["st", "ret"] {
                if let Some(s) = d.get(k).as_str() {
                    f(s);
                }
            }
        }
        "watchdog_set" => {
            if let Some(s) = d.get("s").as_str() {
                f(s);
            }
        }
        "multiple" => {
            for x in d.as_list().unwrap_or_default() {
                targets(x, f);
            }
        }
        _ => {}
    }
}

fn num(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 => format!("{x:.0}"),
        Some(x) => format!("{x}"),
        None => v.as_str().unwrap_or("0").to_owned(),
    }
}

fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| num(v), str::to_owned)
}

/// Words joined for a sentence: "a", "a and b", "a, b and c".
fn joined(v: &[String], and: &str) -> String {
    match v {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {and} {last}", rest.join(", ")),
    }
}

/// The native feature a VTank option names, by its name.
fn option_feature(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "enablecombat" => Some("Auto-Combat"),
        "enablebuffing" => Some("Auto-Buff"),
        "enablelooting" => Some("Auto-Loot"),
        "enablenav" => Some("the route"),
        _ => None,
    }
}

fn truthy(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| {
        let t = text(v).to_ascii_lowercase();
        t == "true" || t == "on" || t == "yes" || t.parse::<f64>().is_ok_and(|x| x != 0.0)
    })
}

/// A condition in words, for "When ..., ...": "pack slots are at most 3". Whether Pyreal can
/// read it.
#[must_use]
pub fn condition_words(c: &Value) -> (String, bool) {
    let d = c.get("data");
    let kind = c.get("kind").as_str().unwrap_or_default();
    let w = match kind {
        "never" => "never".to_owned(),
        "always" => "always".to_owned(),
        "all" | "any" => {
            let parts: Vec<(String, bool)> = d
                .as_list()
                .unwrap_or_default()
                .iter()
                .map(condition_words)
                .collect();
            let ok = parts.iter().all(|(_, ok)| *ok);
            let words: Vec<String> = parts.into_iter().map(|(w, _)| w).collect();
            return (joined(&words, if kind == "all" { "and" } else { "or" }), ok);
        }
        "no" => {
            let (w, ok) = d
                .as_list()
                .and_then(|l| l.first())
                .map_or(("never".to_owned(), true), condition_words);
            return (format!("not ({w})"), ok);
        }
        "chat_match" => format!("a chat line matches {}", text(d)),
        "chat_capture" => format!("a chat line matches {}", text(d.get("p"))),
        "pack_slots_le" => format!("pack slots are at most {}", num(d)),
        "seconds_in_state_ge" => format!("this state has run {} seconds", num(d)),
        "seconds_in_state_persist_ge" => {
            format!("this state has run {} seconds in all", num(d))
        }
        "route_empty" => "the route is done".to_owned(),
        "died" => "you die".to_owned(),
        "vendor_open" => "a vendor's window opens".to_owned(),
        "vendor_closed" => "the vendor's window closes".to_owned(),
        "item_count_le" => format!("you carry at most {} {}", num(d.get("c")), text(d.get("n"))),
        "item_count_ge" => format!(
            "you carry at least {} {}",
            num(d.get("c")),
            text(d.get("n"))
        ),
        "monster_count_within" => {
            let who = d
                .get("n")
                .as_str()
                .filter(|n| !n.is_empty())
                .unwrap_or("monsters");
            format!(
                "{} or more {who} are within {} meters",
                num(d.get("c")),
                num(d.get("r"))
            )
        }
        "monster_priority_count_within" => format!(
            "{} or more monsters of priority {} are within {} meters",
            num(d.get("c")),
            num(d.get("p")),
            num(d.get("r"))
        ),
        "no_monsters_within" => format!("no monsters are within {} meters", num(d.get("r"))),
        "need_to_buff" => "a buff is due".to_owned(),
        "landblock" => "you are in a certain landblock".to_owned(),
        "landcell" => "you stand in a certain cell".to_owned(),
        "portal_entered" => "you enter a portal".to_owned(),
        "portal_exited" => "you leave a portal".to_owned(),
        "spell_time_ge" => format!(
            "spell {} has at least {} seconds left",
            num(d.get("sid")),
            num(d.get("sec"))
        ),
        "spell_time_le" => format!(
            "spell {} has at most {} seconds left",
            num(d.get("sid")),
            num(d.get("sec"))
        ),
        "burden_ge" => format!("your burden is at least {} percent", num(d)),
        "route_distance_ge" => format!("the route is at least {} meters away", num(d.get("dist"))),
        "vital_value_le" => format!("{} is at most {}", text(d.get("v")), num(d.get("n"))),
        "vital_percent_ge" => {
            format!(
                "{} is at least {} percent",
                text(d.get("v")),
                num(d.get("p"))
            )
        }
        "vitae_ge" => format!("vitae is at least {} percent", num(d)),
        "no_kills_for" => format!("nothing has been killed for {} minutes", num(d)),
        "expr" => format!("the expression {} holds", text(d.get("e"))),
        "dialog_popup" => return ("a Yes or No window opens".to_owned(), false),
        _ => return (format!("a condition Pyreal can't read ({kind})"), false),
    };
    (w, true)
}

/// An action in words: "go to state Sell", "rest Auto-Combat".
#[must_use]
pub fn action_words(a: &Value) -> String {
    let d = a.get("data");
    match a.get("kind").as_str().unwrap_or_default() {
        "none" => "do nothing".to_owned(),
        "set_state" => format!("go to state {}", text(d)),
        "chat" => {
            let t = text(d);
            if t.starts_with('/') {
                format!("type {t}")
            } else {
                format!("say {t}")
            }
        }
        "multiple" => {
            let parts: Vec<String> = d
                .as_list()
                .unwrap_or_default()
                .iter()
                .map(action_words)
                .collect();
            joined(&parts, "and")
        }
        "walk" => match d
            .get("name")
            .as_str()
            .filter(|n| !n.is_empty() && !is_no_route(n))
        {
            Some(n) => format!("walk the route {n}"),
            None => "stop the route".to_owned(),
        },
        "call_state" => format!(
            "go to state {}, then back to {}",
            text(d.get("st")),
            text(d.get("ret"))
        ),
        "return_state" => "go back to the state that called".to_owned(),
        "expr" => format!("work out {}", text(d.get("e"))),
        "chat_expr" => format!("say what {} gives", text(d.get("e"))),
        "watchdog_set" => format!(
            "go to state {} unless you move {} meters in {} seconds",
            text(d.get("s")),
            num(d.get("r")),
            num(d.get("t"))
        ),
        "watchdog_clear" => "stop the watchdog".to_owned(),
        "get_option" => format!("read {} into {}", text(d.get("o")), text(d.get("v"))),
        "set_option" => {
            let o = text(d.get("o"));
            match option_feature(&o) {
                Some(f) if truthy(d.get("v")) => format!("let {f} work"),
                Some(f) => format!("rest {f}"),
                None => format!("set {o} to {}", text(d.get("v"))),
            }
        }
        "create_view" => format!("open the view {}", text(d.get("n"))),
        "destroy_view" => format!("close the view {}", text(d.get("n"))),
        "destroy_all_views" => "close every view".to_owned(),
        k => format!("an action Pyreal can't run ({k})"),
    }
}

/// A rule in words: "When pack slots are at most 3, go to state Sell." or "Always: rest
/// Auto-Combat." Whether Pyreal can read its condition.
#[must_use]
pub fn rule_words(rule: &Value) -> (String, bool) {
    let (c, ok) = condition_words(rule.get("condition"));
    let a = action_words(rule.get("action"));
    let mut a = a;
    if let Some(first) = a.get(0..1) {
        a = format!("{}{}", first.to_uppercase(), &a[1..]);
    }
    let words = match c.as_str() {
        "always" => format!("Always: {}.", a.trim_end_matches('.')),
        "never" => format!("Never: {}.", a.trim_end_matches('.')),
        _ => format!("When {c}, {}.", lower_first(&a)),
    };
    (words, ok)
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_lowercase().collect::<String>() + c.as_str()
    })
}

/// What a meta does, read before it runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaReport {
    pub states: usize,
    pub rules: usize,
    pub disabled: usize,
    /// The features its option lines let work or rest.
    pub features: BTreeSet<&'static str>,
    /// The routes kept in the file.
    pub routes: Vec<String>,
    /// Rules whose condition Pyreal can't read.
    pub unreadable: usize,
}

fn walk_actions(a: &Value, f: &mut dyn FnMut(&Value)) {
    f(a);
    if a.get("kind").as_str() == Some("multiple") {
        for x in a.get("data").as_list().unwrap_or_default() {
            walk_actions(x, f);
        }
    }
}

/// The report of a parsed meta.
#[must_use]
pub fn report(v: &Value) -> MetaReport {
    let mut r = MetaReport {
        states: states_of(v).len(),
        ..MetaReport::default()
    };
    for rule in rules(v) {
        r.rules += 1;
        if rule.get("disabled").as_bool() == Some(true) {
            r.disabled += 1;
        }
        if !condition_words(rule.get("condition")).1 {
            r.unreadable += 1;
        }
        walk_actions(rule.get("action"), &mut |a| {
            let d = a.get("data");
            match a.get("kind").as_str().unwrap_or_default() {
                "set_option" => {
                    if let Some(f) = option_feature(&text(d.get("o"))) {
                        r.features.insert(f);
                    }
                }
                "chat" => {
                    let t = text(d).to_ascii_lowercase();
                    let w: Vec<&str> = t.split_whitespace().collect();
                    if matches!(w.first(), Some(&("/vt" | "/mt"))) && w.get(1) == Some(&"opt") {
                        if let Some(f) = w.get(3).and_then(|o| option_feature(o)) {
                            r.features.insert(f);
                        }
                    }
                }
                "walk" => {
                    if let Some(n) = d
                        .get("name")
                        .as_str()
                        .filter(|n| !n.is_empty() && !is_no_route(n))
                    {
                        if !r.routes.iter().any(|x| x == n) {
                            r.routes.push(n.to_owned());
                        }
                    }
                }
                _ => {}
            }
        });
    }
    r
}

/// The report's sentences, for the Metas tab, with what the runner couldn't carry and what this
/// world says of the meta's chain.
#[must_use]
pub fn report_sentences(
    file: &str,
    r: &MetaReport,
    unsupported: &[String],
    world: Option<&str>,
) -> Vec<String> {
    let mut out = vec![format!("Read {file}")];
    let mut first = format!(
        "{} {} and {} {}.",
        r.states,
        if r.states == 1 { "state" } else { "states" },
        r.rules,
        if r.rules == 1 { "rule" } else { "rules" }
    );
    match r.disabled {
        0 => {}
        1 => first.push_str(" One rule is turned off in the file."),
        n => first.push_str(&format!(" {n} rules are turned off in the file.")),
    }
    out.push(first);
    let features: Vec<String> = r.features.iter().map(|f| (*f).to_owned()).collect();
    let mut does = String::new();
    if !features.is_empty() {
        does = format!("It lets {} work or rest", joined(&features, "and"));
    }
    if !r.routes.is_empty() {
        let routes = format!(
            "{} {} kept in the file: {}",
            r.routes.len(),
            if r.routes.len() == 1 {
                "route"
            } else {
                "routes"
            },
            joined(&r.routes, "and")
        );
        does = if does.is_empty() {
            format!("It walks {routes}")
        } else {
            format!("{does}, and walks {routes}")
        };
    }
    if !does.is_empty() {
        out.push(format!("{does}."));
    }
    match r.unreadable {
        0 => {}
        1 => out.push("One rule waits for something Pyreal can't read, so it never holds.".into()),
        n => out.push(format!(
            "{n} rules wait for something Pyreal can't read, so they never hold."
        )),
    }
    for u in unsupported {
        out.push(format!("Pyreal can't run this part: {u}."));
    }
    out.push(world.map_or_else(
        || "On this server everything it uses is allowed.".to_owned(),
        str::to_owned,
    ));
    out.push("Nothing runs until you turn it on.".into());
    out
}

/// What the Metas tab asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaAsk {
    /// Choose the meta in this file of the folder; it is read, and nothing runs.
    Choose(String),
    /// The meta's switch.
    Switch(bool),
    /// Read the chosen file again: back to its first state.
    Reload,
    /// To this state (`/vt setmetastate`).
    GoTo(String),
    /// A command of the Meta panel's.
    Cmd(super::meta_cmds::MetaCmd),
}

/// One rule of the current state, as Waiting On lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleView {
    pub words: String,
    /// What its condition reads now: "Now 41."
    pub reading: Option<String>,
    /// It has run in this stay, and when.
    pub ran: bool,
    pub disabled: bool,
    /// Its condition is one Pyreal can't read.
    pub cannot: bool,
}

/// One state, as the States list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct StateView {
    pub name: String,
    pub rules: usize,
    pub now: bool,
    /// Seconds since it was last left, if it was.
    pub last_here: Option<f64>,
}

/// One rule as the Meta panel lists it, under its state: its condition and its action, a line
/// for each part of an All or Any and each action of a Do All.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaRuleRow {
    pub state: String,
    /// Its place in its state, from 1: the order the meta checks its state's rules.
    pub place: usize,
    /// Its place in the file, from 1.
    pub id: usize,
    /// The condition's lines: the first, then each further part led by "and" or "or".
    pub condition: Vec<String>,
    /// The action's lines.
    pub action: Vec<String>,
    pub disabled: bool,
    /// Its condition is one Pyreal can't read.
    pub cannot: bool,
    /// It has run in this stay in the current state.
    pub ran: bool,
    /// What its condition reads now, for a rule of the current state: "Now 41."
    pub reading: Option<String>,
}

/// `s` with its first letter a capital.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A condition as the Meta panel's lines: an All's or Any's parts each on a line, led by "and" or
/// "or" after the first. Whether Pyreal can read it.
#[must_use]
pub fn condition_lines(c: &Value) -> (Vec<String>, bool) {
    let kind = c.get("kind").as_str().unwrap_or_default();
    let parts = c.get("data").as_list().unwrap_or_default();
    if matches!(kind, "all" | "any") && parts.len() > 1 {
        let word = if kind == "all" { "and" } else { "or" };
        let mut ok = true;
        let lines = parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (w, o) = condition_words(p);
                ok &= o;
                if i == 0 {
                    capital(&w)
                } else {
                    format!("{word} {w}")
                }
            })
            .collect();
        return (lines, ok);
    }
    let (w, ok) = condition_words(c);
    (vec![capital(&w)], ok)
}

/// An action as the Meta panel's lines: a Do All's actions each on a line.
#[must_use]
pub fn action_lines(a: &Value) -> Vec<String> {
    if a.get("kind").as_str() == Some("multiple") {
        let parts = a.get("data").as_list().unwrap_or_default();
        if !parts.is_empty() {
            return parts.iter().map(|p| capital(&action_words(p))).collect();
        }
    }
    vec![capital(&action_words(a))]
}

/// The Metas tab's content.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetaView {
    /// The folder's metas, for Choose a Meta.
    pub files: Vec<MetaFile>,
    /// The chosen file, and its name.
    pub chosen: Option<String>,
    pub name: Option<String>,
    pub on: bool,
    pub state: Option<String>,
    pub seconds_in_state: Option<f64>,
    /// The last state change in words: "it went to Hunt when no monsters were within 20 metres."
    pub last_change: Option<String>,
    /// The last rule that ran, in words, and how long ago.
    pub last_rule: Option<(String, f64)>,
    pub waiting: Vec<RuleView>,
    pub states: Vec<StateView>,
    /// Every rule, by state in the order the file first names them: the Meta panel's list.
    pub rules: Vec<MetaRuleRow>,
    /// Read before it runs: shown in place of the states until it is turned on.
    pub report: Vec<String>,
    /// Why it can't run or doesn't read.
    pub error: Option<String>,
    /// The file changed on disk since it was read.
    pub changed: bool,
    /// The metas folder, for Open the Metas Folder.
    pub folder: Option<PathBuf>,
}

/// A setting as a meta's option left it, and as it was kept before.
pub type SetByMeta = (Option<toml::Value>, Option<toml::Value>);

/// The host's share of the metas: the folder, the chosen meta, what goes to the runner and what
/// it said last.
#[derive(Debug, Default)]
pub struct Metas {
    pub dir: Option<PathBuf>,
    /// The routes folder, for an Embedded Nav Route the meta has no route for.
    pub routes: Option<PathBuf>,
    pub files: Vec<MetaFile>,
    /// The chosen file, its parse, and when it was read.
    pub chosen: Option<String>,
    pub parsed: Option<Value>,
    read_at: Option<std::time::SystemTime>,
    /// The runner loaded the chosen meta.
    pub loaded: Option<String>,
    /// Asks for the runner, as it reads them.
    pub to_runner: VecDeque<Value>,
    /// The runner's last view.
    pub seen: Value,
    /// Turn the meta on once the runner has it (a login with its switch kept on).
    pub want_on: bool,
    /// The Meta Manager asked for that, so turning it on is not the player's input.
    pub want_by_timer: bool,
    /// Why the host stopped the runner, until it asks again.
    pub runner_stopped: Option<String>,
    /// What did not read in the chosen meta was said in chat.
    pub warned: bool,
    /// The last state change's words.
    pub last_change: Option<String>,
    /// The folder as it was when it was last listed: each meta file's name, size and time.
    listed: Option<Vec<FolderEntry>>,
    /// When the folder was last looked at for a change.
    looked_at: Option<std::time::Instant>,
    /// The chosen meta open for editing, in RynthAi's shape.
    pub edit: super::meta_cmds::MetaEditing,
    /// Meta Debug as it was last written to the character's `[metas]` table.
    pub debug_kept: bool,
    /// The meta's switch as that table holds it.
    pub on_kept: bool,
    /// What a meta's options set of Auto-Loot, by key, with what the character's file held then.
    pub loot_set: std::collections::BTreeMap<&'static str, (String, Option<toml::Value>)>,
    /// What a meta's options set of Auto-Combat, by its key in the character's file, with what
    /// was kept there: a row the player changes writes none of these.
    pub combat_set: std::collections::BTreeMap<String, SetByMeta>,
    /// It was on as automation stopped itself, and is kept on until Start or the player's switch.
    pub stopped_on: bool,
}

/// A meta file of the folder as [`Metas::refresh`] compares it: name, size and time written.
type FolderEntry = (String, u64, Option<std::time::SystemTime>);

/// How often [`Metas::refresh`] looks at the folder.
pub const REFRESH_EVERY: std::time::Duration = super::files::listing::LOOK_EVERY;

/// The meta files of `dir` with their size and time written, by name: what changes when a file is
/// added, written or removed. Nothing is read.
fn folder_entries(dir: &Path) -> Vec<FolderEntry> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<FolderEntry> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let file = e.file_name().to_str()?.to_owned();
            if !is_meta_file(&file) {
                return None;
            }
            let md = e.metadata().ok();
            let len = md.as_ref().map_or(0, std::fs::Metadata::len);
            let at = md.and_then(|m| m.modified().ok());
            Some((file, len, at))
        })
        .collect();
    out.sort();
    out
}

impl Metas {
    /// The folder's metas read again.
    pub fn relist(&mut self) {
        self.listed = self.dir.as_deref().map(folder_entries);
        self.files = self.dir.as_deref().map(list).unwrap_or_default();
    }

    /// Read the folder's metas again if a meta file was added, written or removed since they were
    /// last read, looking at most once a [`REFRESH_EVERY`]. Whether the list was read again.
    pub fn refresh(&mut self) -> bool {
        let now = std::time::Instant::now();
        if self
            .looked_at
            .is_some_and(|at| now.duration_since(at) < REFRESH_EVERY)
        {
            return false;
        }
        self.looked_at = Some(now);
        self.refresh_now()
    }

    /// [`Self::refresh`] without waiting: look at the folder now.
    pub fn refresh_now(&mut self) -> bool {
        let entries = self.dir.as_deref().map(folder_entries);
        if entries == self.listed {
            return false;
        }
        self.relist();
        true
    }

    /// Choose `file`: read it and hand it to the runner.
    ///
    /// # Errors
    /// No such file, or it doesn't read.
    pub fn choose(&mut self, file: &str) -> Result<(), String> {
        let dir = self.dir.clone().ok_or("There is no metas folder.")?;
        if !super::files::stays_inside(file) {
            return Err(format!(
                "No file named {file} was found in the metas folder."
            ));
        }
        let path = dir.join(file);
        read(&path)?;
        self.open_for_editing(&path)
            .map_err(|e| format!("{file} doesn't read as a meta. {e}"))?;
        let (text, parsed) = self
            .written_meta()
            .map_err(|e| format!("{file} doesn't read as a meta: {e}"))?;
        self.edit.runner_uids = super::meta_cmds::file_order(&self.edit.rules)
            .iter()
            .map(|i| self.edit.uids[*i])
            .collect();
        self.chosen = Some(
            Path::new(&self.edit.path)
                .file_name()
                .map_or_else(|| file.to_owned(), |f| f.to_string_lossy().into_owned()),
        );
        self.parsed = Some(parsed.clone());
        self.read_at = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.loaded = None;
        self.seen = Value::Nil;
        self.last_change = None;
        self.warned = false;
        self.to_runner.push_back(
            Value::map()
                .with("kind", "choose")
                .with("name", self.chosen.clone().unwrap_or_default())
                .with("text", text)
                .with("start", super::meta_edit::start_state(&self.edit.rules))
                .with("meta", parsed),
        );
        Ok(())
    }

    /// What did not read in the chosen meta, in one line for chat: the first three warnings and
    /// how many more there are. None when it read cleanly.
    #[must_use]
    pub fn warning_line(&self) -> Option<String> {
        const SHOWN: usize = 3;
        let w = &self.edit.warnings;
        let file = self.chosen.as_deref()?;
        if w.is_empty() {
            return None;
        }
        let mut line = format!(
            "{file} did not read cleanly. {}",
            w[..w.len().min(SHOWN)].join(" ")
        );
        match w.len().saturating_sub(SHOWN) {
            0 => {}
            1 => line.push_str(" There is 1 more warning."),
            n => line.push_str(&format!(" There are {n} more warnings.")),
        }
        Some(line)
    }

    /// No meta: the rules cleared, as RynthAi's Load of no file clears them.
    pub fn clear(&mut self) {
        self.chosen = None;
        self.parsed = None;
        self.loaded = None;
        self.last_change = None;
        let e = &mut self.edit;
        e.rules.clear();
        e.navs = super::meta_edit::Navs::default();
        e.uids.clear();
        e.runner_uids.clear();
        e.warnings.clear();
        e.path.clear();
        e.saver.note("Macro cleared.", "");
        self.to_runner
            .push_back(Value::map().with("kind", "clear").with("unloaded", true));
    }

    /// Whether the host stopped the runner and it is not back yet.
    pub(crate) const fn runner_stopped(&self) -> bool {
        self.runner_stopped.is_some()
    }

    /// `line`, in a word the runner answers as a meta's lines, for it to carry out; what comes of it
    /// is told to the player with `tell`, else noted as the meta's.
    ///
    /// # Errors
    /// The runner is stopped: a line kept for it would act long after it was sent.
    pub(crate) fn run_line(&mut self, line: &str, tell: bool) -> Result<(), String> {
        if let Some(why) = &self.runner_stopped {
            return Err(format!("{line} could not run: {why}"));
        }
        self.to_runner.push_back(
            Value::map()
                .with("kind", "line")
                .with("text", line)
                .with("tell", tell),
        );
        Ok(())
    }

    /// The rules the runner says ran, kept by their own number for the panel. With Meta Debug on,
    /// each that ran since the runner last told gets a line in chat.
    pub fn note_fired(&mut self, fired: &Value) -> Vec<String> {
        let Some(map) = fired.as_map() else {
            return Vec::new();
        };
        let mut said = Vec::new();
        let mut now: Vec<(u64, f64)> = Vec::new();
        for (id, ago) in map {
            let (Ok(id), Some(ago)) = (id.parse::<usize>(), ago.as_f64()) else {
                continue;
            };
            let Some(place) = id.checked_sub(1) else {
                continue;
            };
            let Some(&uid) = self.edit.runner_uids.get(place) else {
                continue;
            };
            let before = self.edit.fired.iter().find(|f| f.0 == uid).map(|f| f.1);
            let again = before.is_none_or(|b| ago + 0.05 < b);
            if again && self.edit.debug {
                if let Some(r) = self.edit.rule_of_runner(place).map(|i| &self.edit.rules[i]) {
                    said.push(format!(
                        "[Meta] {} | {} | {}",
                        r.state,
                        described(r.condition.label(), &r.condition_data),
                        described(r.action.label(), &r.action_data)
                    ));
                }
            }
            now.push((uid, ago));
        }
        self.edit.fired = now;
        said
    }

    /// Whether the chosen file changed on disk since it was read.
    #[must_use]
    pub fn changed(&self) -> bool {
        let (Some(dir), Some(f), Some(at)) = (&self.dir, &self.chosen, self.read_at) else {
            return false;
        };
        std::fs::metadata(dir.join(f))
            .and_then(|m| m.modified())
            .is_ok_and(|m| m > at)
    }

    /// A state change the runner told, in words: the rule that sent it there, if one did.
    #[must_use]
    pub fn change_words(&self, state: &str, rule: Option<usize>) -> String {
        let why = rule
            .and_then(|i| self.parsed.as_ref().map(|p| rules(p).get(i - 1).cloned()))
            .flatten()
            .map(|r| condition_words(r.get("condition")).0)
            .filter(|c| c != "always");
        match why {
            Some(c) => format!("Went to state {state} because {}.", past(&c)),
            None => format!("Went to state {state}."),
        }
    }

    /// The tab's view, the runner's last word over the parsed file.
    #[must_use]
    pub fn view(&self, on: bool, world: Option<&str>) -> MetaView {
        let mut v = MetaView {
            files: self.files.clone(),
            chosen: self.chosen.clone(),
            name: self.chosen.as_deref().map(|f| name_of(f).to_owned()),
            on,
            changed: self.changed(),
            folder: self.dir.clone(),
            last_change: self.last_change.clone(),
            ..MetaView::default()
        };
        let Some(parsed) = &self.parsed else {
            return v;
        };
        let s = &self.seen;
        if let Some(e) = s.get("error").as_str() {
            v.error = Some(e.to_owned());
        }
        let unsupported: Vec<String> = s
            .get("unsupported")
            .as_list()
            .unwrap_or_default()
            .iter()
            .filter_map(|u| u.as_str().map(str::to_owned))
            .collect();
        let file = self.chosen.clone().unwrap_or_default();
        v.report = report_sentences(&file, &report(parsed), &unsupported, world);
        let state = s.get("state").as_str().map(str::to_owned);
        v.seconds_in_state = s.get("seconds").as_f64();
        let ran: BTreeSet<usize> = s
            .get("ran")
            .as_list()
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_i64)
            .filter_map(|i| usize::try_from(i).ok())
            .collect();
        let readings: BTreeMap<String, Value> =
            s.get("readings").as_map().cloned().unwrap_or_default();
        let visits = s.get("visits");
        let all = rules(parsed);
        for (name, ids) in states_of(parsed) {
            let now = state.as_deref() == Some(name.as_str());
            for (k, i) in ids.iter().enumerate() {
                let r = &all[i - 1];
                let (condition, ok) = condition_lines(r.get("condition"));
                v.rules.push(MetaRuleRow {
                    state: name.clone(),
                    place: k + 1,
                    id: *i,
                    condition,
                    action: action_lines(r.get("action")),
                    disabled: r.get("disabled").as_bool() == Some(true),
                    cannot: !ok,
                    ran: now && ran.contains(i),
                    reading: if now {
                        readings
                            .get(&i.to_string())
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    } else {
                        None
                    },
                });
            }
            if now {
                for i in &ids {
                    let r = &all[i - 1];
                    let (words, ok) = rule_words(r);
                    v.waiting.push(RuleView {
                        words,
                        reading: readings
                            .get(&i.to_string())
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        ran: ran.contains(i),
                        disabled: r.get("disabled").as_bool() == Some(true),
                        cannot: !ok,
                    });
                }
            }
            v.states.push(StateView {
                last_here: visits.get(&name).as_f64(),
                rules: ids.len(),
                now,
                name,
            });
        }
        if let Some(i) = s.get("last").get("id").as_i64() {
            let i = usize::try_from(i).unwrap_or(0);
            if let Some(r) = i.checked_sub(1).and_then(|k| all.get(k)) {
                v.last_rule = Some((
                    action_words(r.get("action")),
                    s.get("last").get("ago").as_f64().unwrap_or(0.0),
                ));
            }
        }
        v.state = state;
        v
    }
}

/// A rule part for Meta Debug's line: its label, and its data when it has some.
fn described(label: &str, data: &str) -> String {
    if data.is_empty() {
        label.to_owned()
    } else {
        format!("{label} {data}")
    }
}

/// A condition put in the past for "because ...": "pack slots are" becomes "pack slots were".
fn past(c: &str) -> String {
    c.replace(" are ", " were ")
        .replace(" is ", " was ")
        .replace("you die", "you died")
        .replace(" opens", " opened")
        .replace(" closes", " closed")
        .replace(" has run ", " had run ")
        .replace(" has been ", " had been ")
        .replace(" holds", " held")
        .replace("you carry ", "you carried ")
        .replace("you enter ", "you entered ")
        .replace("you leave ", "you left ")
        .replace(" matches ", " matched ")
}

impl super::Native {
    /// The Metas tab's content.
    #[must_use]
    pub fn meta_view(&self) -> MetaView {
        self.metas.view(
            self.engine.meta().is_some(),
            self.meta_world_words().as_deref(),
        )
    }

    /// What this world says of the meta's chain, when it limits it.
    fn meta_world_words(&self) -> Option<String> {
        use pyreal_automation::GateKind;
        use pyreal_plugin_api::BotFeature;
        let st = self.engine.status();
        for f in [BotFeature::Combat, BotFeature::Vitals] {
            if st
                .feature(f)
                .is_some_and(|s| s.gate == GateKind::NotAllowed)
            {
                return Some(format!(
                    "On this server it can't run, because {} isn't allowed.",
                    f.name()
                ));
            }
        }
        (st.meta_gate == GateKind::AtTheKeyboard)
            .then(|| "This server allows this meta to run only during attended play.".to_owned())
    }

    /// A request of the Metas tab's.
    ///
    /// # Errors
    /// What to tell the player: the file doesn't read, no meta is chosen, the world refuses it.
    pub fn meta_ask(&mut self, a: MetaAsk) -> Result<(), String> {
        self.meta_ask_by(a, true)
    }

    /// The engine's meta switch, as the player's input or as the Meta Manager's timer.
    fn engine_meta(&mut self, name: &str, on: bool, players: bool) -> Result<(), String> {
        if players {
            self.engine.set_meta(&mut self.world, name, on)
        } else {
            self.engine.set_meta_by_timer(&mut self.world, name, on)
        }
    }

    /// [`Self::meta_ask`] by the player, or by the Meta Manager, whose switch is not input.
    ///
    /// # Errors
    /// As [`Self::meta_ask`].
    pub(super) fn meta_ask_by(&mut self, a: MetaAsk, players: bool) -> Result<(), String> {
        match a {
            MetaAsk::Choose(file) => {
                self.metas.stopped_on = false;
                if self.engine.meta().is_some() {
                    self.engine_meta("", false, players)?;
                }
                self.metas.relist();
                self.metas.choose(&file)?;
            }
            MetaAsk::Switch(on) => {
                if !on {
                    self.metas.stopped_on = false;
                    self.metas.want_on = false;
                    self.metas.want_by_timer = false;
                    return self.engine_meta("", false, players);
                }
                let Some(file) = self.metas.chosen.clone() else {
                    return Err("Choose a meta first.".into());
                };
                if let Some(e) = self.metas.seen.get("error").as_str() {
                    return Err(format!("{file} can't run: {e}"));
                }
                if let Some(why) = &self.metas.runner_stopped {
                    return Err(format!("{file} can't run: {why}"));
                }
                if self.metas.loaded.as_deref() != Some(file.as_str()) {
                    self.metas.want_on = true;
                    self.metas.want_by_timer = !players;
                    return Ok(());
                }
                self.engine_meta(name_of(&file), true, players)?;
            }
            MetaAsk::Reload => {
                // The folder's list first, so a file put there since shows with no meta chosen.
                self.metas.relist();
                if let Some(file) = self.metas.chosen.clone() {
                    self.metas.choose(&file)?;
                }
            }
            MetaAsk::GoTo(s) => self
                .metas
                .to_runner
                .push_back(Value::map().with("kind", "goto").with("state", s)),
            MetaAsk::Cmd(c) => return self.meta_cmd(c),
        }
        Ok(())
    }

    /// A command of the Meta panel's, applied as RynthAi applies it.
    ///
    /// # Errors
    /// A meta that does not load.
    pub fn meta_cmd(&mut self, c: super::meta_cmds::MetaCmd) -> Result<(), String> {
        use super::meta_cmds::MetaCmd;
        match c {
            MetaCmd::LoadFile(f) => {
                if f.is_empty() {
                    if self.engine.meta().is_some() {
                        self.engine.set_meta(&mut self.world, "", false)?;
                    }
                    self.metas.clear();
                    return Ok(());
                }
                self.meta_ask(MetaAsk::Choose(f.clone()))?;
                let e = &self.metas.edit;
                let n = e.rules.len();
                let mut line =
                    format!("Loaded {n} rule{} from {f}.", if n == 1 { "" } else { "s" });
                if let Some(w) = e.warnings.first() {
                    line += &format!(
                        " It had {} warning{}. {w}",
                        e.warnings.len(),
                        if e.warnings.len() == 1 { "" } else { "s" }
                    );
                    // Said here, so not again when the runner has it.
                    self.metas.warned = true;
                }
                self.world.told.push(line);
            }
            MetaCmd::SaveFile(f) => {
                if !self.metas.save_as(&f) {
                    let why = format!("Meta {}", self.metas.edit.saver.last.text);
                    let a = &mut self.metas.edit.apply;
                    a.seq += 1;
                    a.ok = false;
                    a.text.clone_from(&why);
                    self.world.told.push(why);
                }
            }
            other => {
                let said = self.metas.apply(other);
                self.world.told.extend(said);
            }
        }
        for line in self.metas.edit.saver.log.drain(..) {
            cat_log!(info, "automation", LogCat::Meta, "{line}");
        }
        Ok(())
    }

    /// `/vt meta load <name>`: choose the meta of that name from the folder and turn it on, through
    /// the same gates. The line to tell the player.
    ///
    /// # Errors
    /// No meta of that name: the line lists the ones there are.
    pub fn meta_load(&mut self, name: &str) -> Result<String, String> {
        self.metas.relist();
        let Some(m) = find(&self.metas.files, name).cloned() else {
            let names: Vec<String> = self.metas.files.iter().map(|m| m.name.clone()).collect();
            return Err(if names.is_empty() {
                format!(
                    "No meta called {name}. There are no metas yet. Put a .met or .af file in your metas folder."
                )
            } else {
                format!(
                    "No meta called {name}. Your metas: {}.",
                    joined(&names, "and")
                )
            });
        };
        // The one chosen is loaded again too, from its first state (a meta that begins itself again).
        self.meta_ask(MetaAsk::Choose(m.file.clone()))?;
        self.meta_ask(MetaAsk::Switch(true))?;
        Ok(format!("The meta {} is chosen and turned on.", m.name))
    }

    /// `/vt setmetastate <state>`.
    ///
    /// # Errors
    /// No meta is loaded, or it has no such state.
    pub fn meta_go_to(&mut self, state: &str) -> Result<String, String> {
        let Some(p) = &self.metas.parsed else {
            return Err("No meta is chosen.".into());
        };
        let Some((s, _)) = states_of(p)
            .into_iter()
            .find(|(s, _)| s.eq_ignore_ascii_case(state.trim()))
        else {
            return Err(format!("The meta has no state {state}."));
        };
        self.meta_ask(MetaAsk::GoTo(s.clone()))?;
        Ok(format!("The meta goes to state {s}."))
    }

    /// The runner reads what was asked of it and whether the meta's switch is on.
    /// The folder's list follows the files put in, changed or taken out of it.
    pub(crate) fn metas_poll(&mut self) -> Value {
        self.metas.refresh();
        self.metas.runner_stopped = None;
        let asks: Vec<Value> = self.metas.to_runner.drain(..).collect();
        Value::map()
            .with("asks", Value::List(asks))
            .with("on", self.engine.meta().is_some())
    }

    /// The host stopped the runner, for `reason`: the player is told of the chosen meta, which
    /// waits to be loaded, and turned on again if it was on, once the runner is back.
    pub(crate) fn metas_runner_stopped(&mut self, reason: &str) {
        self.metas.runner_stopped = Some(format!(
            "the meta runner was stopped ({reason}). /plugin reload {RUNNER} starts it again."
        ));
        // A line sent before the stop is not run once the runner is back.
        let line = |a: &Value| a.get("kind").as_str() == Some("line");
        self.metas.to_runner.retain(|a| !line(a));
        let Some(file) = self.metas.chosen.clone() else {
            return;
        };
        self.metas.want_on |= self.engine.meta().is_some();
        let _ = self.engine_meta("", false, false);
        self.metas.to_runner.clear();
        if let Err(why) = self.metas.choose(&file) {
            self.world.told.push(why);
            return;
        }
        self.world.told.push(format!(
            "The meta {} is not running. It loads again once its runner is back.",
            name_of(&file)
        ));
    }

    /// The runner's view of the meta it plays.
    pub(crate) fn metas_publish(&mut self, v: Value) {
        let loaded = v.get("loaded").as_str().map(str::to_owned);
        let failed = v.get("error").as_str().map(str::to_owned);
        if let (Some(c), Some(e)) = (&self.metas.chosen, &failed) {
            if self.metas.loaded.is_none() && self.metas.seen.get("error").as_str() != Some(e) {
                self.world
                    .told
                    .push(format!("The meta {} can't run: {e}", name_of(c)));
            }
        }
        self.metas.loaded = loaded;
        let said = self.metas.note_fired(v.get("fired"));
        self.world.told.extend(said);
        self.metas.seen = v;
        let has_chosen = self.metas.loaded.is_some() && self.metas.loaded == self.metas.chosen;
        // What did not read is said once, when the runner has the chosen meta.
        if has_chosen && !self.metas.warned {
            self.metas.warned = true;
            self.world.told.extend(self.metas.warning_line());
        }
        if self.metas.want_on && has_chosen {
            self.metas.want_on = false;
            let players = !std::mem::take(&mut self.metas.want_by_timer);
            // The Meta Manager turns nothing on where it is held now.
            if !players && self.meta_schedule_hold().is_some() {
                return;
            }
            if let Err(why) = self.meta_ask_by(MetaAsk::Switch(true), players) {
                self.world.told.push(why);
            }
        }
    }

    /// The meta went to `state` (from `old`, by the rule at `rule` in its file).
    pub(crate) fn metas_state(&mut self, state: &str, old: Option<&str>, rule: Option<usize>) {
        self.engine.meta_state(state);
        // The monster rules' match expressions read it as `metastate`.
        self.combat.set_meta_state(state);
        if old.is_some() {
            let words = self.metas.change_words(state, rule);
            self.metas.last_change = Some(words.clone());
            self.engine.meta_note(&words);
        }
    }

    /// The meta chose a route to walk (`nil`: it stopped its route): a new one each time, but one
    /// chosen again only as automation starts again (`resumed`) goes on where it was.
    ///
    /// # Errors
    /// The route doesn't read, or no meta is on.
    pub(crate) fn metas_route(&mut self, v: &Value, resumed: bool) -> Result<(), String> {
        if v.is_nil() {
            self.hunt.set_route(None);
            return self.engine.meta_route(&mut self.world, None);
        }
        let name = v
            .get("name")
            .as_str()
            .filter(|n| !n.is_empty() && !is_no_route(n))
            .unwrap_or("the meta's route")
            .to_owned();
        let route = super::hunt::route_of(v, &name)?;
        let route = std::sync::Arc::new(route);
        if resumed {
            self.hunt.set_route(Some(route));
        } else {
            self.hunt.load_route(route);
        }
        self.engine.meta_route(&mut self.world, Some(&name))
    }

    /// RynthAi's `NavrouteEmpty`: no route, one with no points of its own, or one walked once to
    /// its end.
    #[must_use]
    pub(crate) fn route_empty(&self) -> bool {
        use pyreal_automation::RouteKind;
        self.hunt
            .route()
            .is_none_or(|r| r.points.is_empty() || r.kind == RouteKind::Follow)
            || self.hunt.route_finished()
    }

    /// Why a give of every match leaves `id` out (RynthAi's `ItemProtectionReason`), or `None`.
    #[must_use]
    pub(crate) fn give_kept(
        &self,
        frame: &crate::HookFrame<'_>,
        id: pyreal_primitives::ObjectId,
        to_player: bool,
    ) -> Option<&'static str> {
        /// Int property 114, `Attuned`.
        const ATTUNED: u32 = 114;
        let name = frame.world.weenie(id)?.pwd.name.trim().to_lowercase();
        if self.items_in_use().contains(&name) {
            return Some("on your weapon or consumable lists");
        }
        let safety = frame.view.sell_safety(id);
        let attuned =
            safety.attuned || crate::reads::int(frame.world, id, ATTUNED).is_some_and(|v| v > 0);
        if attuned && to_player {
            return Some("attuned");
        }
        safety.retained.then_some("retained")
    }

    /// Metres over the ground from `from` to the route's nearest point to walk to (RynthAi's
    /// `DistAnyRoutePT_GE`); `None` with no such point.
    #[must_use]
    pub(crate) fn route_distance(&self, from: &pyreal_automation::Place) -> Option<f64> {
        use pyreal_automation::Waypoint;
        let on_map = |p| crate::places::global(&super::inventory::position_of(p));
        let (x, y, _) = on_map(from);
        self.hunt
            .route()?
            .points
            .iter()
            .filter_map(|p| match p {
                Waypoint::Walk(at) | Waypoint::Doorway(at) => {
                    let (px, py, _) = on_map(at);
                    Some(pyreal_primitives::num::math::hypot(px - x, py - y))
                }
                _ => None,
            })
            .min_by(f64::total_cmp)
    }

    /// The chosen meta and its switch, written to the character's `[metas]` table when they
    /// changed; a meta turned off gives Auto-Combat back the player's route.
    pub(super) fn keep_metas(&mut self) {
        let now = (self.metas.chosen.clone(), self.engine.meta().is_some());
        let debug = self.metas.edit.debug;
        self.metas.stopped_on &= self.stopped_run.is_some() && !now.1;
        // The switch stays kept on while a login waits for the runner to turn it on.
        let on =
            now.1 || self.metas.want_on || self.metas.stopped_on || self.dun_nav_to.took_meta_off();
        if now == self.metas_kept && debug == self.metas.debug_kept && on == self.metas.on_kept {
            return;
        }
        self.metas.debug_kept = debug;
        self.metas.on_kept = on;
        if self.metas_kept.1 && !now.1 {
            let route = match (&self.where_to_hunt.route, &self.files) {
                (Some(name), Some(f)) => super::hunt::load_route(&f.routes_dir(), name).ok(),
                _ => None,
            };
            self.hunt.set_route(route);
        }
        self.metas_kept = now;
        if self.files.is_none() {
            return;
        }
        let mut t = toml::Table::new();
        if let Some(c) = &self.metas_kept.0 {
            t.insert("chosen".into(), c.as_str().into());
        }
        t.insert("on".into(), on.into());
        if debug {
            t.insert("debug".into(), true.into());
        }
        self.doc.set_section("metas", t);
        if let Err(e) = self.save() {
            cat_log!(
                warn,
                "automation",
                LogCat::Meta,
                "The chosen meta was not kept: {e}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_embedded_routes_name_is_cleaned_as_rynthai_cleans_it() {
        // RynthAi's MetaTests on EmbedNavName.Clean.
        assert_eq!(clean_route_name(" [None] "), "None");
        assert_eq!(clean_route_name("None]"), "None");
        assert_eq!(clean_route_name("[None"), "None");
        assert_eq!(clean_route_name("Hive [East]"), "Hive [East]");
        assert_eq!(clean_route_name("[a] [b]"), "[a] [b]");
        assert!(is_no_route("[none]") && !is_no_route("Nonesuch"));
        assert_eq!(legacy_route_name("nav0__MatronHive1_nav"), "MatronHive1");
        assert_eq!(legacy_route_name("nav12_Hive_Loop"), "Hive Loop");
        assert_eq!(legacy_route_name("navigate"), "navigate");
    }

    #[test]
    fn a_meta_in_an_older_text_keeps_its_letters() {
        let dir = std::env::temp_dir().join(format!("pyreal-meta-latin1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch");
        let path = dir.join("Caf\u{e9}.af");
        let text =
            "STATE: {Default}\n\tIF:\tChatMatch {Caf\u{e9} is open}\n\t\tDO:\tChat {Ol\u{e9}}\n";
        let latin1: Vec<u8> = text.chars().map(|c| c as u8).collect();
        std::fs::write(&path, latin1).expect("writes");
        assert_eq!(read(&path).as_deref(), Ok(text));
        // The editor opens it with the same letters.
        let kept = format!("{:?}", crate::automation::meta_edit::load(&path));
        assert!(
            kept.contains("Caf\u{e9} is open") && kept.contains("Ol\u{e9}"),
            "{kept}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_a_shared_file_gives_never_leaves_its_folder() {
        use crate::automation::{files::stays_inside, hunt, meta_edit};
        let top = std::env::temp_dir().join(format!("pyreal-names-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let dir = top.join("Nav");
        std::fs::create_dir_all(dir.join("Hives")).expect("scratch");
        let nav = "uTank2 NAV 1.2\n4\n1\n0\n33.8\n42.2\n0\n0\n";
        std::fs::write(top.join("Outside.nav"), nav).expect("writes");
        std::fs::write(dir.join("Hives/Loop.nav"), nav).expect("writes");
        let outside = top.join("Outside").to_string_lossy().into_owned();
        for name in [
            outside.as_str(),
            "../Outside",
            "Hives/../../Outside",
            "Hives\\..\\..\\Outside",
            "\\\\localhost\\share\\Outside",
            "//localhost/share/Outside",
            "C:\\Outside",
            "C:Outside",
        ] {
            assert!(!stays_inside(name), "{name}");
            assert!(route_file(&dir, name).is_none(), "{name}");
            assert!(meta_edit::read_route(&dir, name).is_none(), "{name}");
            assert!(
                hunt::load_route(&dir, &format!("{name}.nav"))
                    .is_err_and(|e| e.contains("was found in the routes folder")),
                "{name}"
            );
        }
        // A route in a subfolder is still found.
        assert!(stays_inside("Hives/Loop"));
        assert!(route_file(&dir, "Hives/Loop").is_some());
        assert!(meta_edit::read_route(&dir, "Hives/Loop").is_some());
        assert!(hunt::load_route(&dir, "Hives/Loop.nav").is_ok());
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_route_the_meta_does_not_carry_comes_from_the_routes_folder_by_name() {
        let dir = std::env::temp_dir().join(format!("pyreal-meta-routes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        std::fs::write(
            dir.join("Hive Loop.nav"),
            "uTank2 NAV 1.2
4
1
0
33.8
42.2
0
0
",
        )
        .expect("writes");
        let text = "STATE: {Default}
	IF:	Always
		DO:	DoAll
			EmbedNav nav0__Hive_Loop_nav {nav0__Hive_Loop_nav}
			EmbedNav Patrol {Patrol}
			EmbedNav none {[None]}
			EmbedNav gone {Gone}
			EmbedNav camp {camp}
";
        let mut meta = parse(text).expect("reads");
        let done = fill_routes(&mut meta, Some(&dir));
        assert_eq!(done, ["nav0__Hive_Loop_nav"]);
        let all = rules(&meta)[0]
            .get("action")
            .get("data")
            .as_list()
            .unwrap()
            .to_vec();
        assert_eq!(
            all[0]
                .get("data")
                .get("route")
                .get("points")
                .as_list()
                .map(<[Value]>::len),
            Some(1)
        );
        assert_eq!(all[1].get("kind").as_str(), Some("chat"));
        assert_eq!(all[1].get("data").as_str(), Some("/ra dunnav-patrol"));
        assert_eq!(all[4].get("kind").as_str(), Some("chat"));
        assert_eq!(all[4].get("data").as_str(), Some("/ra camp on"));
        assert_eq!(
            all[2]
                .get("data")
                .get("route")
                .get("points")
                .as_list()
                .map(<[Value]>::len),
            Some(0)
        );
        assert!(
            all[3].get("data").get("route").is_nil(),
            "a route nowhere stays missing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    const HUNT: &str = "STATE: {Default}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetState {Hunt}\n\
STATE: {Hunt}\n\
\tIF:\tMainSlotsLE 3\n\
\t\tDO:\tSetState {Sell}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetOpt {EnableCombat} {True}\n\
STATE: {Sell}\n\
\t~~ @disabled\n\
\tIF:\tAlways\n\
\t\tDO:\tChat {/say never}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetOpt {EnableCombat} {False}\n";

    #[test]
    fn a_metas_rules_read_in_plain_words_and_its_report_counts_what_it_does() {
        let v = parse(HUNT).expect("reads");
        let names: Vec<String> = states_of(&v).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Default", "Hunt", "Sell"]);
        let all = rules(&v);
        assert_eq!(
            rule_words(&all[1]).0,
            "When pack slots are at most 3, go to state Sell."
        );
        assert_eq!(rule_words(&all[2]).0, "Always: Let Auto-Combat work.");
        assert_eq!(rule_words(&all[4]).0, "Always: Rest Auto-Combat.");
        let r = report(&v);
        assert_eq!((r.states, r.rules, r.disabled), (3, 5, 1));
        let s = report_sentences("Hunt.af", &r, &[], None);
        assert_eq!(
            s,
            [
                "Read Hunt.af",
                "3 states and 5 rules. One rule is turned off in the file.",
                "It lets Auto-Combat work or rest.",
                "On this server everything it uses is allowed.",
                "Nothing runs until you turn it on."
            ]
        );
        let m = Metas {
            parsed: Some(v),
            ..Metas::default()
        };
        assert_eq!(
            m.change_words("Sell", Some(2)),
            "Went to state Sell because pack slots were at most 3."
        );
        assert_eq!(m.change_words("Hunt", Some(1)), "Went to state Hunt.");
    }

    #[test]
    fn a_meta_is_found_by_its_name_or_file() {
        let dir = std::env::temp_dir().join(format!("pyreal-metas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let into = dir.join("metas");
        std::fs::create_dir_all(&into).unwrap();
        std::fs::write(into.join("Colier Mines Hunt.af"), HUNT).unwrap();
        std::fs::write(into.join("Colier Mines Hunt (2).af"), HUNT).unwrap();
        let files = list(&into);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].states, 3);
        assert_eq!(
            find(&files, "colier mines hunt").map(|m| m.file.as_str()),
            Some("Colier Mines Hunt.af")
        );
        assert!(find(&files, "Lugian Citadl").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_named_in_another_case_is_the_same_state() {
        let v = parse(
            "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tSetState {hunt}\n~~ }\n\
             STATE: {Hunt} ~~ {\n\tIF:\tAlways\n\t\tDO:\tCallState {gone} {DEFAULT}\n~~ }\n",
        )
        .expect("reads");
        assert_eq!(
            states_of(&v),
            [
                ("Default".to_owned(), vec![1]),
                ("Hunt".to_owned(), vec![2]),
                ("gone".to_owned(), vec![]),
            ]
        );
    }

    #[test]
    fn the_meta_panel_lists_every_rule_under_its_state_a_line_a_part() {
        let m = Metas {
            chosen: Some("Hunt.af".into()),
            parsed: Some(parse(HUNT).expect("reads")),
            seen: Value::map()
                .with("state", "Hunt")
                .with("ran", Value::List(vec![Value::from(3_i64)]))
                .with("readings", Value::map().with("2", "Now 5.")),
            ..Metas::default()
        };
        let v = m.view(true, None);
        let rows: Vec<(&str, usize, usize)> = v
            .rules
            .iter()
            .map(|r| (r.state.as_str(), r.place, r.id))
            .collect();
        assert_eq!(
            rows,
            [
                ("Default", 1, 1),
                ("Hunt", 1, 2),
                ("Hunt", 2, 3),
                ("Sell", 1, 4),
                ("Sell", 2, 5)
            ]
        );
        assert_eq!(v.rules[1].condition, ["Pack slots are at most 3"]);
        assert_eq!(v.rules[1].action, ["Go to state Sell"]);
        assert_eq!(v.rules[1].reading.as_deref(), Some("Now 5."));
        assert!(v.rules[2].ran && !v.rules[1].ran);
        assert_eq!(v.rules[2].action, ["Let Auto-Combat work"]);
        assert!(v.rules[3].disabled && !v.rules[4].disabled);
        // Only the current state's rules have run or read anything.
        assert!(v
            .rules
            .iter()
            .filter(|r| r.state != "Hunt")
            .all(|r| !r.ran && r.reading.is_none()));

        let part = |kind: &str, data: Value| Value::map().with("kind", kind).with("data", data);
        let all = part(
            "all",
            Value::List(vec![
                part("pack_slots_le", Value::from(3_i64)),
                part("died", Value::Nil),
            ]),
        );
        assert_eq!(
            condition_lines(&all),
            (
                vec![
                    "Pack slots are at most 3".to_owned(),
                    "and you die".to_owned()
                ],
                true
            )
        );
        let some = part(
            "any",
            Value::List(vec![
                part("died", Value::Nil),
                part("dialog_popup", Value::Nil),
            ]),
        );
        assert_eq!(
            condition_lines(&some).0,
            ["You die", "or a Yes or No window opens"]
        );
        assert!(!condition_lines(&some).1, "a part Pyreal can't read");
        let both = part(
            "multiple",
            Value::List(vec![
                part("set_state", Value::from("Sell")),
                part("chat", Value::from("/say hi")),
            ]),
        );
        assert_eq!(action_lines(&both), ["Go to state Sell", "Type /say hi"]);
    }

    #[test]
    fn the_list_follows_metas_put_in_changed_or_taken_out_of_the_folder() {
        let dir = std::env::temp_dir().join(format!("pyreal-metas-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Hunt.af"), HUNT).unwrap();
        let mut m = Metas {
            dir: Some(dir.clone()),
            ..Metas::default()
        };
        m.relist();
        let names = |m: &Metas| m.files.iter().map(|f| f.file.clone()).collect::<Vec<_>>();
        assert_eq!(names(&m), ["Hunt.af"]);
        assert!(!m.refresh_now(), "nothing changed, nothing is read");

        // Put in.
        std::fs::write(dir.join("4Hives.af"), HUNT).unwrap();
        // Not a meta: the list is not read again for it.
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert!(m.refresh_now());
        assert_eq!(names(&m), ["4Hives.af", "Hunt.af"]);
        assert!(!m.refresh_now());

        // Changed: a file that no longer reads is listed with why.
        std::fs::write(
            dir.join("4Hives.af"),
            "not a meta at all, and longer than before",
        )
        .unwrap();
        assert!(m.refresh_now());
        assert!(m.files[0].error.is_some() || m.files[0].states != 3);

        // Taken out.
        std::fs::remove_file(dir.join("4Hives.af")).unwrap();
        assert!(m.refresh_now());
        assert_eq!(names(&m), ["Hunt.af"]);

        // Looked at once a second at most.
        std::fs::write(dir.join("Late.af"), HUNT).unwrap();
        assert!(m.refresh());
        std::fs::remove_file(dir.join("Late.af")).unwrap();
        assert!(!m.refresh(), "within the second: not looked at");
        assert_eq!(names(&m), ["Hunt.af", "Late.af"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
