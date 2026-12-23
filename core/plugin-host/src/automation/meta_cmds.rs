//! The Meta panel's commands, applied by the host as RynthAi's `ApplyMetaCommand` applies them
//! (RynthSuite `vps/release/2026.12.12.2`, `LegacyDashboardRenderer`): each changes the rules of
//! the meta open for editing, writes its file at once through [`MetaSaver`], and hands the runner
//! the rules as written. An edit leaves the state, its clocks, the watchdog and the rules that ran
//! in this stay as they were; applying source, loading a meta and setting the state start the
//! state again, as RynthAi's `ForceStateReset` does.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::path::{Path, PathBuf};

use pyreal_plugin_api::Value;

use super::meta_edit::{
    self, ci_eq, culture_order, keep_hidden, replace_rule, MetaRule, MetaSaver, Navs, SaveResult,
};
use super::metas::{fill_routes, Metas};

/// A command of the Meta panel's (RynthCore's `MetaCommand` ops other than the Meta Manager's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaCmd {
    /// Meta Debug: each rule that runs is said in chat.
    SetDebug(bool),
    /// To this state, started again.
    SetState(String),
    /// Load the meta in this file of the folder; an empty name clears the meta.
    LoadFile(String),
    /// Save As: the rules written to this file of the folder, which is then the meta's.
    SaveFile(String),
    /// The Source view's text, read and put in place of the rules.
    SetSource(String),
    AddRule(MetaRule),
    /// The rule at `index` edited. `keep_name`: the edit carried no name, so the rule keeps its own.
    UpdateRule {
        index: usize,
        rule: MetaRule,
        keep_name: bool,
    },
    DeleteRule(usize),
    /// Up or down past the next rule of the same state.
    MoveUp(usize),
    MoveDown(usize),
    /// Up or down one place in the whole list.
    MoveRule {
        index: usize,
        up: bool,
    },
    /// `rule`, a copy of the rule at `index`, put after it.
    DuplicateRule {
        index: usize,
        rule: MetaRule,
        keep_name: bool,
    },
    SetRuleEnabled(usize, bool),
}

/// The meta open for editing: RynthAi's rules, its embedded routes, its file and the results the
/// panel shows.
#[derive(Debug, Clone, Default)]
pub struct MetaEditing {
    pub rules: Vec<MetaRule>,
    pub navs: Navs,
    /// The meta's file, its whole path; empty when it has none.
    pub path: String,
    /// What was read with it that did not read.
    pub warnings: Vec<String>,
    pub saver: MetaSaver,
    /// The last Apply of the Source view: its number, whether it was applied, and its words.
    pub apply: SaveResult,
    /// Each rule's own number, which an edit keeps and a copy does not.
    pub uids: Vec<u64>,
    next_uid: u64,
    /// The rule each of the runner's rules is (by its place in the file the runner was given,
    /// from 0): its own number.
    pub runner_uids: Vec<u64>,
    /// Meta Debug.
    pub debug: bool,
    /// The rules that ran and when, by own number, as the runner last told: seconds ago.
    pub fired: Vec<(u64, f64)>,
}

impl MetaEditing {
    fn fresh_uids(&mut self) {
        self.uids = (0..self.rules.len())
            .map(|_| {
                self.next_uid += 1;
                self.next_uid
            })
            .collect();
    }

    fn new_uid(&mut self) -> u64 {
        self.next_uid += 1;
        self.next_uid
    }

    fn has(&self, i: usize) -> bool {
        i < self.rules.len()
    }

    fn no_such_rule(&self, i: usize) -> String {
        format!(
            "Edit not applied. Rule {} isn't in the meta any more (it has {}). The list was out of date, so reopen the rule.",
            i + 1,
            self.rules.len()
        )
    }

    /// The rule a runner's rule is, by its place in the file from 0.
    #[must_use]
    pub fn rule_of_runner(&self, place: usize) -> Option<usize> {
        let uid = self.runner_uids.get(place)?;
        self.uids.iter().position(|u| u == uid)
    }

    /// The nearest rule before or after `index` in the same state.
    fn same_state_neighbour(&self, index: usize, up: bool) -> Option<usize> {
        let state = &self.rules.get(index)?.state;
        if up {
            (0..index).rev().find(|j| self.rules[*j].state == *state)
        } else {
            (index + 1..self.rules.len()).find(|j| self.rules[*j].state == *state)
        }
    }
}

/// The places of `rules` in the order the writer puts them in a file: by state, states in .NET's
/// string order, each state's rules in list order.
#[must_use]
pub fn file_order(rules: &[MetaRule]) -> Vec<usize> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, r) in rules.iter().enumerate() {
        match groups.iter_mut().find(|(k, _)| *k == r.state) {
            Some(g) => g.1.push(i),
            None => groups.push((&r.state, vec![i])),
        }
    }
    groups.sort_by(|a, b| culture_order(a.0, b.0));
    groups.into_iter().flat_map(|g| g.1).collect()
}

/// The meta files of `dir` as RynthAi's picker lists them: no meta first, then each `.met` as
/// `[met] name` and each `.af` as `[af]  name`, in name order whatever the case; a name that
/// starts "--" is left out. The file and what the picker shows.
#[must_use]
pub fn picker_files(dir: &Path) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "-- None --".to_owned())];
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut found: Vec<(String, String)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let file = e.file_name().to_str()?.to_owned();
            let p = Path::new(&file);
            let stem = p.file_stem()?.to_str()?.to_owned();
            if stem.starts_with("--") {
                return None;
            }
            let ext = p.extension()?.to_str()?.to_lowercase();
            match ext.as_str() {
                "met" => Some((file, format!("[met] {stem}"))),
                "af" => Some((file, format!("[af]  {stem}"))),
                _ => None,
            }
        })
        .collect();
    found.sort_by_key(|f| f.1.to_lowercase());
    out.extend(found);
    out
}

/// `text` with its first letter a capital.
fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

impl Metas {
    /// The meta in `path` read for editing: its rules, routes and file. False, with the reason
    /// in `why`, when it has no rules and is not a blank meta.
    pub(crate) fn open_for_editing(&mut self, path: &Path) -> Result<(), String> {
        let loaded = meta_edit::load(path);
        if loaded.rules.is_empty() && !loaded.is_blank() {
            return Err(match loaded.warnings.first() {
                Some(w) => format!(
                    "No rules read, with {} warning{}. {w}",
                    loaded.warnings.len(),
                    if loaded.warnings.len() == 1 { "" } else { "s" }
                ),
                None => "No rules found. Is it a profile?".to_owned(),
            });
        }
        let e = &mut self.edit;
        e.rules = loaded.rules;
        e.navs = loaded.navs;
        e.warnings = loaded.warnings;
        e.path = path.to_string_lossy().into_owned();
        e.fresh_uids();
        e.fired.clear();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        e.saver.note(&format!("Loaded {name}"), &e.path);
        e.saver.loaded(path);
        // The routes a rule names from the routes folder go into the meta as it is held here.
        // The file is written with them at the player's next edit, never on loading.
        let folder = self.routes.clone().unwrap_or_default();
        meta_edit::embed_missing(&e.rules, &mut e.navs, &folder);
        Ok(())
    }

    /// The rules as written, read as the runner reads a meta, with the routes from the routes
    /// folder that the meta does not carry.
    ///
    /// # Errors
    /// The written text does not read.
    pub(crate) fn written_meta(&self) -> Result<(String, Value), String> {
        let e = &self.edit;
        let (text, mut parsed) = match meta_edit::runner_meta_with_lone_braces(&e.rules, &e.navs) {
            Some(m) => m,
            None => meta_edit::runner_meta(&e.rules, &e.navs)?,
        };
        fill_routes(&mut parsed, self.routes.as_deref());
        Ok((text, parsed))
    }

    /// Hands the runner the rules as they are now. `reset`: the state starts again.
    pub(crate) fn push_rules(&mut self, reset: bool) {
        let (text, parsed) = match self.written_meta() {
            Ok(m) => m,
            Err(e) => {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::Meta,
                    "The edited meta did not read back: {e}"
                );
                return;
            }
        };
        let order = file_order(&self.edit.rules);
        let new_uids: Vec<u64> = order.iter().map(|i| self.edit.uids[*i]).collect();
        let mut keep = Value::map();
        for (k, uid) in new_uids.iter().enumerate() {
            if let Some(old) = self.edit.runner_uids.iter().position(|u| u == uid) {
                keep = keep.with(&(k + 1).to_string(), i64::try_from(old + 1).unwrap_or(0));
            }
        }
        self.edit.runner_uids = new_uids;
        self.parsed = Some(parsed.clone());
        let _ = text;
        self.to_runner.push_back(
            Value::map()
                .with("kind", "rules")
                .with("meta", parsed)
                .with("keep", keep)
                .with("reset", reset),
        );
    }

    /// Writes the file after a rule command (RynthAi's `TryAutoSaveMetaCmd`): a `.met` is saved as
    /// the `.af` beside it, which is the meta's file from then on. What to say in chat.
    fn autosave(&mut self, change: &str) -> Option<String> {
        let folder = self.routes.clone().unwrap_or_default();
        let e = &mut self.edit;
        let met = Path::new(&e.path)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("met"))
            .then(|| PathBuf::from(&e.path));
        let mut path = std::mem::take(&mut e.path);
        e.saver
            .save_current(&mut path, &e.rules, &mut e.navs, &folder, change);
        e.path = path;
        let file_name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let said = met.filter(|_| e.saver.last.ok).map(|met| {
            let name = file_name(Path::new(&e.path));
            let beside = file_name(&met.with_extension("af"));
            if name == beside {
                format!(
                    "Converted the .met to {name} for editing. The original .met is left untouched."
                )
            } else {
                format!(
                    "Converted the .met to {name} for editing, because {beside} is already there. The original .met is left untouched."
                )
            }
        });
        if said.is_some() {
            if let Some(f) = Path::new(&self.edit.path).file_name() {
                self.chosen = Some(f.to_string_lossy().into_owned());
            }
            self.relist();
        }
        said.or_else(|| self.edit.saver.to_say.take())
    }

    fn refuse(&mut self, why: &str, op: &str) {
        let p = self.edit.path.clone();
        self.edit.saver.refuse(why, &p, op);
    }

    /// Saves and hands the runner the rules after an edit, when the runner reads them; else puts
    /// back the rules as they were (`before`) and refuses the edit with the reader's error. A meta
    /// that didn't read before the edit is saved as before.
    fn commit(
        &mut self,
        change: &str,
        before: (Vec<MetaRule>, Navs, Vec<u64>),
        said: &mut Vec<String>,
    ) {
        if let Err(e) = meta_edit::runner_meta(&self.edit.rules, &self.edit.navs) {
            if meta_edit::runner_meta(&before.0, &before.1).is_ok() {
                (self.edit.rules, self.edit.navs, self.edit.uids) = before;
                let why = format!("The change could not be saved. {}", sentence(&e));
                self.refuse(&why, change);
                said.push(why);
                return;
            }
        }
        if !meta_edit::reads_back(&self.edit.rules) && meta_edit::reads_back(&before.0) {
            (self.edit.rules, self.edit.navs, self.edit.uids) = before;
            let why = "The change could not be saved. Its text would not read back the same from \
                       the meta file. Look for a brace without its partner or a line break in it.";
            self.refuse(why, change);
            said.push(why.into());
            return;
        }
        said.extend(self.autosave(change));
        self.push_rules(false);
    }

    fn report_apply(&mut self, ok: bool, text: String) -> String {
        let a = &mut self.edit.apply;
        a.seq += 1;
        a.ok = ok;
        a.text.clone_from(&text);
        text
    }

    /// Applies `cmd`. The lines to say in chat.
    pub fn apply(&mut self, cmd: MetaCmd) -> Vec<String> {
        let mut said = Vec::new();
        let before = (
            self.edit.rules.clone(),
            self.edit.navs.clone(),
            self.edit.uids.clone(),
        );
        match cmd {
            MetaCmd::SetDebug(on) => self.edit.debug = on,
            MetaCmd::SetState(s) => {
                if !s.is_empty() {
                    self.to_runner
                        .push_back(Value::map().with("kind", "goto").with("state", s));
                }
            }
            MetaCmd::LoadFile(_) | MetaCmd::SaveFile(_) => {
                // The host's Native answers these: they choose files.
            }
            MetaCmd::SetSource(text) => {
                if text.is_empty() {
                    said.push(self.report_apply(
                        false,
                        "Source not applied, because the source is empty.".into(),
                    ));
                    return said;
                }
                let loaded = meta_edit::af_read::read(&text);
                let w = loaded.warnings.first().map(|w| {
                    format!(
                        ", with {} warning{}. {w}",
                        loaded.warnings.len(),
                        if loaded.warnings.len() == 1 { "" } else { "s" }
                    )
                });
                if loaded.rules.is_empty() {
                    let why = w.unwrap_or_else(|| ". Check the syntax.".into());
                    said.push(self.report_apply(
                        false,
                        format!("The source could not be applied. 0 rules read{why}"),
                    ));
                } else if let Err(e) = meta_edit::runner_meta(&loaded.rules, &loaded.navs) {
                    // Only rules the runner reads replace the meta and its file.
                    let why = format!("The source could not be applied. {}", sentence(&e));
                    said.push(self.report_apply(false, why));
                } else {
                    let n = loaded.rules.len();
                    self.edit.rules = loaded.rules;
                    self.edit.navs = loaded.navs;
                    self.edit.fresh_uids();
                    said.extend(self.autosave("set_source"));
                    self.push_rules(true);
                    let tail = w.unwrap_or_else(|| ".".into());
                    said.push(
                        self.report_apply(true, format!("Applied the source, {n} rules{tail}")),
                    );
                }
                return said;
            }
            MetaCmd::AddRule(rule) => {
                self.embed_picked(&rule, None);
                self.edit.rules.push(rule);
                let uid = self.edit.new_uid();
                self.edit.uids.push(uid);
                let n = self.edit.rules.len();
                self.commit(&format!("add_rule (now {n} rules)"), before, &mut said);
            }
            MetaCmd::UpdateRule {
                index,
                mut rule,
                keep_name,
            } => {
                let Some(was) = self.edit.rules.get(index).cloned() else {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, "update_rule");
                    return said;
                };
                if keep_name {
                    rule.name.clone_from(&was.name);
                }
                self.embed_picked(&rule, Some(&was));
                replace_rule(&mut self.edit.rules, index, rule);
                self.commit(&format!("update_rule {}", index + 1), before, &mut said);
            }
            MetaCmd::DeleteRule(index) => {
                if !self.edit.has(index) {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, "delete_rule");
                    return said;
                }
                self.edit.rules.remove(index);
                self.edit.uids.remove(index);
                self.commit(&format!("delete_rule {}", index + 1), before, &mut said);
            }
            MetaCmd::MoveUp(index) | MetaCmd::MoveDown(index) => {
                let up = matches!(cmd, MetaCmd::MoveUp(_));
                let op = if up { "move_up" } else { "move_down" };
                if !self.edit.has(index) {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, op);
                    return said;
                }
                if let Some(other) = self.edit.same_state_neighbour(index, up) {
                    self.edit.rules.swap(index, other);
                    self.edit.uids.swap(index, other);
                    self.commit(&format!("{op} {}", index + 1), before, &mut said);
                } else {
                    let p = self.edit.path.clone();
                    self.edit.saver.note(
                        "Nothing to move. The rule is already at that end of its state.",
                        &p,
                    );
                }
            }
            MetaCmd::MoveRule { index, up } => {
                if !self.edit.has(index) {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, "move_rule");
                    return said;
                }
                let other = if up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1)
                };
                match other.filter(|o| self.edit.has(*o)) {
                    Some(o) => {
                        self.edit.rules.swap(index, o);
                        self.edit.uids.swap(index, o);
                        let dir = if up { "up" } else { "down" };
                        self.commit(&format!("move_rule {} {dir}", index + 1), before, &mut said);
                    }
                    None => {
                        let p = self.edit.path.clone();
                        self.edit.saver.note(
                            "Nothing to move. The rule is already at that end of the list.",
                            &p,
                        );
                    }
                }
            }
            MetaCmd::DuplicateRule {
                index,
                mut rule,
                keep_name,
            } => {
                let Some(from) = self.edit.rules.get(index).cloned() else {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, "duplicate_rule");
                    return said;
                };
                self.embed_picked(&rule, Some(&from));
                keep_hidden(&from, &mut rule);
                if keep_name {
                    rule.name.clone_from(&from.name);
                }
                self.edit.rules.insert(index + 1, rule);
                let uid = self.edit.new_uid();
                self.edit.uids.insert(index + 1, uid);
                self.commit(&format!("duplicate_rule {}", index + 1), before, &mut said);
            }
            MetaCmd::SetRuleEnabled(index, on) => {
                if !self.edit.has(index) {
                    let why = self.edit.no_such_rule(index);
                    self.refuse(&why, "set_rule_enabled");
                    return said;
                }
                self.edit.rules[index].enabled = on;
                self.commit(
                    &format!("set_rule_enabled {}", index + 1),
                    before,
                    &mut said,
                );
            }
        }
        said
    }

    /// A route a rule picked is copied in from the routes folder, in place of the meta's older
    /// copy (`MetaNavEmbedding.EmbedPicked`).
    fn embed_picked(&mut self, after: &MetaRule, before: Option<&MetaRule>) {
        let Some(folder) = self.routes.clone() else {
            return;
        };
        let had = before.map(|b| meta_edit::route_names(std::slice::from_ref(b)));
        for name in meta_edit::route_names(std::slice::from_ref(after)) {
            if had
                .as_ref()
                .is_some_and(|h| h.iter().any(|n| ci_eq(n, &name)))
            {
                continue;
            }
            let Some(lines) = meta_edit::read_route(&folder, &name) else {
                continue;
            };
            if let Some(old) = self.edit.navs.find_key(&name) {
                self.edit.navs.remove(&old);
            }
            self.edit.navs.set(&name, lines);
        }
    }

    /// Save As (RynthAi's `SaveMetaAs`): the rules written to `file` in the folder, which is then
    /// the meta's file. False when it was not written.
    pub fn save_as(&mut self, file: &str) -> bool {
        let Some(dir) = self.dir.clone() else {
            self.refuse("Not saved, because there is no metas folder.", "save_file");
            return false;
        };
        if file.trim().is_empty() {
            self.refuse("Not saved, because no file name was given.", "save_file");
            return false;
        }
        let mut name = file.trim().to_owned();
        // A file in the Meta folder only, as the picker lists them.
        if name.contains(['/', '\\']) || Path::new(&name).is_absolute() {
            self.refuse(
                "Not saved, because a meta's name can't name a folder.",
                "save_file",
            );
            return false;
        }
        if !Path::new(&name)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("af"))
        {
            name.push_str(".af");
        }
        let path: PathBuf = dir.join(&name);
        let p = path.to_string_lossy().into_owned();
        let folder = self.routes.clone().unwrap_or_default();
        let e = &mut self.edit;
        if !e
            .saver
            .save_to(&p, &e.rules, &mut e.navs, &folder, "Save As", "")
        {
            return false;
        }
        e.path = p;
        self.chosen = Some(name);
        self.relist();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::meta_edit::{Act, Cond};

    /// A metas folder of its own in the temp folder, with `files` copied in from the fixtures.
    fn folder(tag: &str, files: &[&str]) -> (PathBuf, Metas) {
        let dir =
            std::env::temp_dir().join(format!("pyreal-meta-cmds-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metas");
        for f in files {
            std::fs::copy(fixtures.join(f), dir.join(f)).unwrap();
        }
        let mut m = Metas::default();
        m.dir = Some(dir.clone());
        m.routes = Some(dir.clone());
        m.relist();
        (dir, m)
    }

    fn last_ask(m: &Metas) -> Value {
        m.to_runner.back().cloned().unwrap_or(Value::Nil)
    }

    #[test]
    fn an_edit_is_written_at_once_and_the_runner_keeps_the_rules_that_ran() {
        let (dir, mut m) = folder("edit", &["hunt.af"]);
        m.choose("hunt.af").unwrap();
        assert_eq!(m.edit.rules.len(), 4);
        let mut rule = m.edit.rules[1].clone();
        rule.condition_data = "Mana Stone,7".into();
        let said = m.apply(MetaCmd::UpdateRule {
            index: 1,
            rule,
            keep_name: true,
        });
        assert!(said.is_empty());
        assert!(m.edit.saver.last.ok, "{}", m.edit.saver.last.text);
        assert_eq!(m.edit.saver.last.text, "Saved hunt.af (4 rules)");
        let text = std::fs::read_to_string(dir.join("hunt.af")).unwrap();
        assert!(text.contains("ItemCountLE 7 {Mana Stone}"), "{text}");
        assert!(dir.join("hunt.af.bak").exists());
        let ask = last_ask(&m);
        assert_eq!(ask.get("kind").as_str(), Some("rules"));
        assert_eq!(ask.get("reset").as_bool(), Some(false));
        // Every rule kept its place for the runner: the edit kept the rule's own number.
        for k in 1..=4 {
            assert_eq!(ask.get("keep").get(&k.to_string()).as_i64(), Some(k));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moving_goes_past_the_next_rule_of_the_same_state_and_says_when_it_cannot() {
        let (dir, mut m) = folder("move", &["hunt.af"]);
        m.choose("hunt.af").unwrap();
        let first = m.edit.rules[0].clone();
        m.apply(MetaCmd::MoveDown(0));
        assert_eq!(m.edit.rules[1], first);
        let seq = m.edit.saver.last.seq;
        m.apply(MetaCmd::MoveUp(3));
        assert_eq!(m.edit.saver.last.seq, seq + 1);
        assert_eq!(
            m.edit.saver.last.text,
            "Nothing to move. The rule is already at that end of its state."
        );
        m.apply(MetaCmd::MoveRule { index: 0, up: true });
        assert_eq!(
            m.edit.saver.last.text,
            "Nothing to move. The rule is already at that end of the list."
        );
        m.apply(MetaCmd::DeleteRule(9));
        assert!(!m.edit.saver.last.ok);
        assert_eq!(
            m.edit.saver.last.text,
            "Edit not applied. Rule 10 isn't in the meta any more (it has 4). The list was out of date, so reopen the rule."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_edit_of_a_met_saves_the_af_beside_it_and_the_meta_is_that_file_from_then_on() {
        let (dir, mut m) = folder("met", &["hunt.met"]);
        m.choose("hunt.met").unwrap();
        let said = m.apply(MetaCmd::SetRuleEnabled(0, false));
        assert_eq!(
            said,
            ["Converted the .met to hunt.af for editing. The original .met is left untouched."]
        );
        assert_eq!(m.chosen.as_deref(), Some("hunt.af"));
        assert!(dir.join("hunt.af").exists());
        assert_eq!(
            std::fs::read(dir.join("hunt.met")).unwrap(),
            std::fs::read(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metas/hunt.met")
            )
            .unwrap()
        );
        assert!(m.files.iter().any(|f| f.file == "hunt.af"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_edit_of_a_met_leaves_another_af_of_its_name_alone_and_says_the_name_used() {
        let (dir, mut m) = folder("met-taken", &["hunt.met"]);
        std::fs::write(dir.join("hunt.af"), "another meta").unwrap();
        m.relist();
        m.choose("hunt.met").unwrap();
        let said = m.apply(MetaCmd::SetRuleEnabled(0, false));
        assert_eq!(
            said,
            ["Converted the .met to hunt 2.af for editing, because hunt.af is already there. The original .met is left untouched."]
        );
        assert_eq!(m.chosen.as_deref(), Some("hunt 2.af"));
        assert_eq!(
            std::fs::read_to_string(dir.join("hunt.af")).unwrap(),
            "another meta"
        );
        assert!(!dir.join("hunt.af.bak").exists());
        // The next edit is written to the same file and says nothing.
        assert!(m.apply(MetaCmd::SetRuleEnabled(0, true)).is_empty());
        assert_eq!(m.edit.saver.last.text, "Saved hunt 2.af (3 rules)");
        assert!(!dir.join("hunt 3.af").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn choosing_a_meta_that_names_a_route_leaves_its_file_as_it_was() {
        let (dir, mut m) = folder("no-write", &[]);
        let text = "~~ my notes\nSTATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tEmbedNav walk {[none]}\n~~ }\n";
        std::fs::write(dir.join("walker.af"), text).unwrap();
        std::fs::write(
            dir.join("walk.nav"),
            "uTank2 NAV 1.2\r\n2\r\n1\r\n0\r\n1\r\n2\r\n0\r\n0\r\n",
        )
        .unwrap();
        m.relist();
        m.choose("walker.af").unwrap();
        // The route is in the meta as it is held and run, and the file is as it was.
        assert!(m.edit.navs.get("walk").is_some());
        assert_eq!(
            std::fs::read_to_string(dir.join("walker.af")).unwrap(),
            text
        );
        assert!(!dir.join("walker.af.bak").exists());
        m.choose("walker.af").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("walker.af")).unwrap(),
            text
        );
        // The player's edit writes it, with the route.
        m.apply(MetaCmd::SetRuleEnabled(0, false));
        assert!(m.edit.saver.last.ok, "{}", m.edit.saver.last.text);
        let written = std::fs::read_to_string(dir.join("walker.af")).unwrap();
        assert!(written.contains("NAVDATA: walk"), "{written}");
        assert_eq!(
            std::fs::read_to_string(dir.join("walker.af.bak")).unwrap(),
            text
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_edit_says_once_that_the_file_changed_on_disk_and_leaves_it() {
        let (dir, mut m) = folder("outside", &["hunt.af"]);
        m.choose("hunt.af").unwrap();
        std::fs::write(dir.join("hunt.af"), "written by another program").unwrap();
        let said = m.apply(MetaCmd::SetRuleEnabled(0, false));
        assert_eq!(
            said,
            ["The meta was not saved, because hunt.af changed on disk after it was loaded. Load it again to take that change, or use Save As to write these rules."]
        );
        assert!(!m.edit.saver.last.ok);
        assert!(m.apply(MetaCmd::SetRuleEnabled(0, true)).is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("hunt.af")).unwrap(),
            "written by another program"
        );
        // Save As is the player's own word, and edits are written again after it.
        assert!(m.save_as("hunt"));
        assert!(m.apply(MetaCmd::SetRuleEnabled(0, false)).is_empty());
        assert_eq!(m.edit.saver.last.text, "Saved hunt.af (4 rules)");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Source the runner can't read, such as a count that isn't a number, is refused with the
    /// reader's error, and the rules and the file stay as they were.
    #[test]
    fn applying_source_the_runner_cant_read_leaves_the_meta_and_its_file_alone() {
        let (dir, mut m) = folder("invalid-item-count", &[]);
        let file = "count.af";
        let path = dir.join(file);
        let valid = "STATE: {Default} ~~ {\n\tIF:\tItemCountGE 2 {Opal}\n\t\tDO:\tNone\n~~ }\n";
        std::fs::write(&path, valid).unwrap();
        m.choose(file).unwrap();
        m.to_runner.clear();
        let before = std::fs::read(&path).unwrap();
        let rules = m.edit.rules.clone();
        let seq = m.edit.apply.seq;

        let said = m.apply(MetaCmd::SetSource(valid.replace("GE 2", "GE abc")));
        let after = std::fs::read(&path).unwrap();
        let mut fresh = Metas::default();
        fresh.dir = Some(dir.clone());
        let reload = fresh.choose(file);
        let _ = std::fs::remove_dir_all(&dir);

        assert!(m.edit.apply.seq > seq);
        assert!(!m.edit.apply.ok, "{said:?}");
        assert!(m.edit.apply.text.contains("not a whole number"), "{said:?}");
        assert_eq!(after, before);
        assert!(m.edit.rules == rules);
        assert!(m.to_runner.is_empty());
        assert!(reload.is_ok(), "{reload:?}");
    }

    /// A rule edit the runner can't read, such as a count that isn't a number, is refused with the
    /// reader's error, and the rules and the file stay as they were.
    #[test]
    fn a_rule_edit_the_runner_cant_read_leaves_the_meta_and_its_file_alone() {
        let (dir, mut m) = folder("invalid-rule-edit", &[]);
        let file = "count.af";
        let path = dir.join(file);
        let valid = "STATE: {Default} ~~ {\n\tIF:\tItemCountGE 2 {Opal}\n\t\tDO:\tNone\n~~ }\n";
        std::fs::write(&path, valid).unwrap();
        m.choose(file).unwrap();
        m.to_runner.clear();
        let before = std::fs::read(&path).unwrap();
        let rules = m.edit.rules.clone();
        let bad = meta_edit::af_read::read(&valid.replace("GE 2", "GE abc"))
            .rules
            .remove(0);

        let added = m.apply(MetaCmd::AddRule(bad.clone()));
        let updated = m.apply(MetaCmd::UpdateRule {
            index: 0,
            rule: bad,
            keep_name: false,
        });
        let after = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        for said in [&added, &updated] {
            assert!(
                said.iter().any(|l| l.contains("not a whole number")),
                "{said:?}"
            );
        }
        assert!(!m.edit.saver.last.ok);
        assert_eq!(after, before);
        assert!(m.edit.rules == rules);
        assert!(m.to_runner.is_empty());
    }

    #[test]
    fn applying_source_puts_its_rules_in_place_and_starts_the_state_again() {
        let (dir, mut m) = folder("source", &["hunt.af"]);
        m.choose("hunt.af").unwrap();
        let said = m.apply(MetaCmd::SetSource(
            "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {/say hi}\n~~ }\n".into(),
        ));
        assert_eq!(said, ["Applied the source, 1 rules."]);
        assert_eq!(m.edit.rules.len(), 1);
        assert_eq!(m.edit.apply.seq, 1);
        assert_eq!(last_ask(&m).get("reset").as_bool(), Some(true));
        let said = m.apply(MetaCmd::SetSource("nothing here".into()));
        assert_eq!(
            said,
            ["The source could not be applied. 0 rules read. Check the syntax."]
        );
        assert!(!m.edit.apply.ok);
        let said = m.apply(MetaCmd::SetSource(String::new()));
        assert_eq!(said, ["Source not applied, because the source is empty."]);
        assert_eq!(m.edit.rules.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An edit to one rule leaves the text of the others as it was in the file.
    #[test]
    fn a_chat_match_with_braces_or_tildes_outlives_an_edit_to_another_rule() {
        let (dir, mut m) = folder("braces", &[]);
        let path = dir.join("xp.af");
        let line = r"ChatMatch You gain \d{3} xp";
        let text = format!(
            "STATE: {{Default}} ~~ {{\n\tIF:\t{line}\n\t\tDO:\tChat {{/say a ~~ b}}\n\tIF:\tAlways\n\t\tDO:\tNone\n~~ }}\n"
        );
        std::fs::write(&path, text).unwrap();
        m.choose("xp.af").unwrap();
        let pattern = m.edit.rules[0].condition_data.clone();
        m.apply(MetaCmd::AddRule(MetaRule {
            state: "Default".into(),
            condition: Cond::ChatMessage,
            condition_data: "one ~~ two".into(),
            ..MetaRule::default()
        }));
        let read = meta_edit::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(pattern, r"You gain \d{3} xp");
        assert_eq!(read.rules[0].condition_data, r"You gain \d{3} xp");
        assert_eq!(read.rules[0].action_data, "/say a ~~ b");
        assert_eq!(read.rules[2].condition_data, "one ~~ two");
    }

    /// Seeded edits with awkward text: the file holds the rules the window shows, or the edit is
    /// refused and nothing changes.
    #[test]
    fn a_rule_edit_is_kept_whole_in_the_file_or_refused() {
        const PARTS: [&str; 14] = [
            "gain", " ", "{", "}", "{3}", "~~", ";", ",", "\n", "\t", "~~ }", "IF:", "\u{e9}",
            "[a]",
        ];
        let (dir, mut m) = folder("awkward", &["hunt.af"]);
        let path = dir.join("hunt.af");
        m.choose("hunt.af").unwrap();
        let mut seed = 11u64;
        let mut rnd = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from((seed >> 33) % n.max(1) as u64).unwrap_or(0)
        };
        let conds = [
            Cond::ChatMessage,
            Cond::Expression,
            Cond::ChatCapture,
            Cond::ItemCountGe,
            Cond::MobsByName,
            Cond::Always,
        ];
        let acts = [
            Act::Chat,
            Act::Expression,
            Act::SetState,
            Act::CallState,
            Act::SetOption,
            Act::GetOption,
            Act::CreateView,
            Act::SetWatchdog,
            Act::None,
        ];
        let kept = |rules: &[MetaRule]| -> Vec<[String; 6]> {
            file_order(rules)
                .into_iter()
                .map(|i| {
                    let r = &rules[i];
                    [
                        r.state.clone(),
                        format!("{:?} {:?}", r.condition, r.action),
                        r.condition_data.trim().to_owned(),
                        r.action_data.trim().to_owned(),
                        r.children.len().to_string(),
                        r.action_children.len().to_string(),
                    ]
                })
                .collect()
        };
        let (mut written, mut refused) = (0, 0);
        for turn in 0..800 {
            let mut words = |most: usize| -> String {
                (0..=rnd(most)).map(|_| PARTS[rnd(PARTS.len())]).collect()
            };
            let (a, b, c) = (words(4), words(4), words(2));
            let condition = conds[rnd(conds.len())];
            let action = acts[rnd(acts.len())];
            let rule = MetaRule {
                state: if rnd(5) == 0 { c } else { "Hunt".into() },
                condition,
                condition_data: match condition {
                    Cond::ItemCountGe => format!("{a},2"),
                    Cond::MobsByName => format!("{a},5,2"),
                    Cond::Always => String::new(),
                    _ => a,
                },
                action,
                action_data: match action {
                    Act::SetOption | Act::GetOption | Act::CreateView => format!("Opt;{b}"),
                    Act::SetWatchdog => format!("{};10;60", b.replace(';', "")),
                    Act::None => String::new(),
                    _ => b,
                },
                call_return_state: if action == Act::CallState {
                    "Hunt".into()
                } else {
                    String::new()
                },
                ..MetaRule::default()
            };
            let was = kept(&m.edit.rules);
            let index = rnd(m.edit.rules.len());
            let cmd = if m.edit.rules.len() < 12 {
                MetaCmd::AddRule(rule)
            } else {
                MetaCmd::UpdateRule {
                    index,
                    rule: rule.clone(),
                    keep_name: false,
                }
            };
            m.apply(cmd);
            if m.edit.saver.last.ok {
                written += 1;
            } else {
                refused += 1;
                assert_eq!(kept(&m.edit.rules), was, "turn {turn}");
            }
            assert_eq!(
                kept(&meta_edit::load(&path).rules),
                kept(&m.edit.rules),
                "turn {turn}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(written > 100 && refused > 100, "{written} {refused}");
    }

    #[test]
    fn a_new_rule_and_a_copy_go_in_and_save_as_names_the_meta_s_file() {
        let (dir, mut m) = folder("add", &["hunt.af"]);
        m.choose("hunt.af").unwrap();
        m.apply(MetaCmd::AddRule(MetaRule {
            state: "Rest".into(),
            condition: Cond::Always,
            action: Act::SetState,
            action_data: "Default".into(),
            ..MetaRule::default()
        }));
        assert_eq!(m.edit.saver.last.text, "Saved hunt.af (5 rules)");
        let copy = m.edit.rules[0].clone();
        m.apply(MetaCmd::DuplicateRule {
            index: 0,
            rule: copy.clone(),
            keep_name: true,
        });
        assert_eq!(m.edit.rules[1], copy);
        assert_ne!(m.edit.uids[0], m.edit.uids[1]);
        assert!(m.save_as("copy"));
        assert_eq!(m.chosen.as_deref(), Some("copy.af"));
        assert_eq!(m.edit.saver.last.text, "Saved copy.af (6 rules)");
        assert!(!m.save_as("  "));
        assert_eq!(
            m.edit.saver.last.text,
            "Not saved, because no file name was given."
        );
        // A name that leads out of the Meta folder is refused and nothing is written.
        for out in ["../escaped", "sub/escaped", "..\\escaped", "/tmp/escaped"] {
            assert!(!m.save_as(out), "{out}");
            assert_eq!(
                m.edit.saver.last.text,
                "Not saved, because a meta's name can't name a folder."
            );
        }
        assert!(!dir.parent().unwrap().join("escaped.af").exists());
        assert!(!dir.join("sub").exists());
        assert_eq!(m.chosen.as_deref(), Some("copy.af"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_picker_lists_no_meta_first_then_each_file_by_name_with_its_kind() {
        let (dir, _) = folder("picker", &["hunt.af", "hunt.met", "every-word.af"]);
        std::fs::write(dir.join("--skip.af"), "x").unwrap();
        let shown: Vec<String> = picker_files(&dir).into_iter().map(|f| f.1).collect();
        assert_eq!(
            shown,
            ["-- None --", "[af]  every-word", "[af]  hunt", "[met] hunt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_order_is_by_state_in_net_s_order_and_list_order_within() {
        let r = |s: &str| MetaRule::in_state(s);
        let rules = [r("b"), r("A"), r("b"), r("a")];
        assert_eq!(file_order(&rules), [3, 1, 0, 2]);
    }
}
