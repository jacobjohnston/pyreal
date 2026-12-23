//! One meta read and measured: what in it Pyreal can't run, as findings.
//!
//! The file is read by Pyreal's own reader (`metas::parse`), chosen in Pyreal's own runner (whose
//! report lists what it could not carry), its expressions compiled by Pyreal's engine, its chat lines
//! sent as the runner's meta sends them, its views laid out as the runner shows them, and its chat
//! patterns compiled by the host's matcher. Nothing is decided here from a list of names Pyreal is
//! thought to lack: each answer is Pyreal's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pyreal_plugin_api::Value;
use pyreal_plugin_host::automation::metas;
use pyreal_plugin_host::calls::BOT_VERBS;
use pyreal_plugin_host::pattern::Patterns;

use crate::vm::{option_answered, verb_of, Runner, Vm};

/// What kind of thing a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// The file does not read.
    Read,
    /// The reader read a part differently from how it is written (an unbraced argument cut at its
    /// first space).
    Lossy,
    /// The runner did not load it, or listed a part it can't run.
    Runner,
    /// An expression names a function the engine doesn't have.
    Function,
    /// An expression does not compile, for another reason.
    Compile,
    /// A command word (`/mt`, `/ub`, `/vt` ...) a meta sends that nothing answers.
    Command,
    /// An option (VTank's, or UtilityBelt's as `ub:<name>`) a meta sets or reads that nothing takes.
    Option,
    /// A chat pattern the host's matcher does not compile.
    Pattern,
    /// A view that does not read, or a control in one shown only as a label.
    View,
    /// Something the compare note found the runner does not wire, counted from the file; the
    /// harness can't see whether the runner answers it, so it does not count as blocking.
    Watch,
}

impl Category {
    /// Its name in the report.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Lossy => "lossy",
            Self::Runner => "runner",
            Self::Function => "function",
            Self::Compile => "compile",
            Self::Command => "command",
            Self::Option => "option",
            Self::Pattern => "pattern",
            Self::View => "view",
            Self::Watch => "watch",
        }
    }

    /// Whether a meta with such a finding can't run as written. A view shown in part still runs;
    /// a watched item can't be measured here.
    #[must_use]
    pub fn blocks(self) -> bool {
        !matches!(self, Self::View | Self::Watch)
    }

    /// Every category, in report order.
    pub const ALL: [Self; 10] = [
        Self::Read,
        Self::Lossy,
        Self::Runner,
        Self::Function,
        Self::Compile,
        Self::Command,
        Self::Option,
        Self::Pattern,
        Self::View,
        Self::Watch,
    ];
}

/// One thing a meta asks that Pyreal can't do.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub category: Category,
    /// What it is, as the ranking groups it: a function name, a command's first words, an option.
    pub item: String,
    /// An example from the meta: the expression, the line, the message.
    pub detail: String,
}

/// One meta, measured.
#[derive(Debug, Clone, Default)]
pub struct MetaResult {
    pub file: String,
    pub states: usize,
    pub rules: usize,
    pub expressions: usize,
    pub chat_lines: usize,
    pub views: usize,
    pub findings: Vec<Finding>,
}

impl MetaResult {
    /// Whether anything in it stops it running as written.
    #[must_use]
    pub fn blocked(&self) -> bool {
        self.findings.iter().any(|f| f.category.blocks())
    }
}

/// What a meta's rules hold, gathered from its parsed form.
#[derive(Debug, Default)]
struct Parts {
    exprs: Vec<String>,
    lines: Vec<String>,
    patterns: Vec<String>,
    views: Vec<(String, String)>,
    options: Vec<(String, &'static str)>,
    watch: Vec<(String, String)>,
}

fn text_of(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Num(x) => x.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !s.trim().is_empty() && !v.contains(&s) {
        v.push(s);
    }
}

impl Parts {
    fn expr(&mut self, e: &str) {
        for line in chatbox_lines(e) {
            self.line(&line);
        }
        push_unique(&mut self.exprs, e.to_owned());
    }

    fn line(&mut self, line: &str) {
        // `/ub mexec <expression>` runs an expression: it is measured as one too.
        let words: Vec<&str> = line.split_whitespace().collect();
        if verb_of(line).as_deref() == Some("ub")
            && words
                .get(1)
                .is_some_and(|w| w.eq_ignore_ascii_case("mexec"))
        {
            let rest = words[2..].join(" ");
            if !rest.is_empty() {
                push_unique(&mut self.exprs, rest);
            }
        }
        push_unique(&mut self.lines, line.to_owned());
    }

    fn condition(&mut self, c: &Value) {
        let d = c.get("data");
        match c.get("kind").as_str().unwrap_or_default() {
            "all" | "any" | "no" => {
                for x in d.as_list().unwrap_or_default() {
                    self.condition(x);
                }
            }
            "expr" => self.expr(&text_of(d.get("e"))),
            "chat_match" => push_unique(&mut self.patterns, text_of(d)),
            "chat_capture" => push_unique(&mut self.patterns, text_of(d.get("p"))),
            "need_to_buff" => self.watch.push((
                "NeedToBuff".into(),
                "the runner gives its meta no buff check, so it may never hold".into(),
            )),
            _ => {}
        }
    }

    fn action(&mut self, a: &Value) {
        let d = a.get("data");
        match a.get("kind").as_str().unwrap_or_default() {
            "multiple" => {
                for x in d.as_list().unwrap_or_default() {
                    self.action(x);
                }
            }
            "expr" | "chat_expr" => self.expr(&text_of(d.get("e"))),
            "chat" => self.line(&text_of(d)),
            "set_option" => {
                self.options.push((text_of(d.get("o")), "SetOpt"));
                let v = text_of(d.get("v"));
                if v.contains('[') || v.starts_with(['$', '@', '&']) {
                    self.watch.push((
                        "SetOpt value is an expression".into(),
                        format!("{} = {v}", text_of(d.get("o"))),
                    ));
                }
            }
            "get_option" => self.options.push((text_of(d.get("o")), "GetOpt")),
            "create_view" => self.views.push((text_of(d.get("n")), text_of(d.get("x")))),
            _ => {}
        }
    }
}

/// The lines an expression types through `chatbox[...]`: the text when the argument is plain,
/// and its first quoted part when it is built (`chatbox[\`/mt give \`+$item]`).
#[must_use]
pub fn chatbox_lines(e: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = e.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("chatbox[") {
        let name_at = from + at;
        let start = name_at + "chatbox[".len();
        from = start;
        // Not the tail of a longer name.
        let before = lower[..name_at].chars().last();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let rest = e[start..].trim_start();
        let text = if let Some(q) = rest.strip_prefix('`') {
            let mut s = String::new();
            let mut chars = q.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(n) = chars.next() {
                            s.push(n);
                        }
                    }
                    '`' => break,
                    c => s.push(c),
                }
            }
            s
        } else {
            let mut s = String::new();
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(n) = chars.next() {
                            s.push(n);
                        }
                    }
                    ']' | '+' => break,
                    c => s.push(c),
                }
            }
            s
        };
        let text = text.trim().to_owned();
        if text.starts_with('/') || text.starts_with('@') {
            out.push(text);
        }
    }
    out
}

/// The functions an expression calls, lower case: each name directly followed by `[`, not a
/// variable's (`$x[`), inside backticks too (the text a template, `listmap` or `exec` runs later).
#[must_use]
pub fn functions_in(e: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let chars: Vec<char> = e.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let sigil = start > 0 && matches!(chars[start - 1], '$' | '@' | '&' | '.');
            if !sigil && chars.get(i) == Some(&'[') {
                out.insert(
                    chars[start..i]
                        .iter()
                        .collect::<String>()
                        .to_ascii_lowercase(),
                );
            }
            continue;
        }
        i += 1;
    }
    out
}

/// A command line's first words as the ranking groups them: `/mt usep`, `/vt opt set`,
/// `/vt nav load`.
#[must_use]
pub fn command_key(line: &str) -> String {
    let verb = verb_of(line).unwrap_or_default();
    let words: Vec<String> = line
        .split_whitespace()
        .skip(1)
        .map(str::to_ascii_lowercase)
        .collect();
    let w = |i: usize| words.get(i).cloned().unwrap_or_default();
    let key = if w(0) == "opt" || (verb == "vt" && matches!(w(0).as_str(), "nav" | "loot" | "meta"))
    {
        format!("/{verb} {} {}", w(0), w(1))
    } else {
        format!("/{verb} {}", w(0))
    };
    key.trim().to_owned()
}

/// An option a line sets or reads, with how it names it: VTank's by its name, UtilityBelt's as
/// `ub:<name>`.
fn option_of_line(line: &str) -> Option<String> {
    let verb = verb_of(line)?;
    let words: Vec<&str> = line.split_whitespace().skip(1).collect();
    if !words.first()?.eq_ignore_ascii_case("opt") {
        return None;
    }
    let name = words.get(2)?.to_ascii_lowercase();
    Some(if verb == "ub" {
        format!("ub:{name}")
    } else {
        name
    })
}

/// A reader's error's kind: without its line, and with the text it quotes left out (`"empty"`, the
/// name of VTank's no-route, kept).
#[must_use]
pub fn read_error_kind(e: &str) -> String {
    let e = e.trim();
    let e = match e.strip_prefix("line ") {
        Some(rest) => rest.split_once(": ").map_or(rest, |(n, m)| {
            if n.chars().all(|c| c.is_ascii_digit()) {
                m
            } else {
                rest
            }
        }),
        None => e,
    };
    let mut out = String::new();
    let mut rest = e;
    while let Some(open) = rest.find('"') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('"') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let quoted = &after[..close];
        out.push_str(if quoted == "empty" {
            "\"empty\""
        } else {
            "\"…\""
        });
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether the meta's text writes `e` as an unbraced argument (`Expr a b c`) that goes on past it
/// on the same line: the reader took only its first word.
#[must_use]
pub fn cut_unbraced(text: &str, e: &str) -> bool {
    if e.is_empty() {
        return false;
    }
    text.lines().any(|line| {
        let mut l = line.trim_start();
        for tag in ["IF:", "DO:"] {
            if let Some(r) = l.strip_prefix(tag) {
                l = r.trim_start();
            }
        }
        let Some(sp) = l.find(char::is_whitespace) else {
            return false;
        };
        let arg = l[sp..].trim_start();
        arg.strip_prefix(e)
            .is_some_and(|after| after.starts_with([' ', '\t']) && !after.trim().is_empty())
    })
}

/// A compile error's kind, without the expression it quotes.
fn error_kind(e: &str) -> String {
    let e = e.trim();
    for cut in [" in ", ": "] {
        if let Some(i) = e.find(cut) {
            return e[..i].to_owned();
        }
    }
    e.to_owned()
}

/// What the harness needs from Pyreal once, for every meta: its expression functions.
#[derive(Debug)]
pub struct Harness {
    pub vm: Vm,
    pub runner: Runner,
    pub functions: BTreeSet<String>,
    patterns: Patterns,
}

impl Harness {
    /// The VMs, with the engine's function list read.
    ///
    /// # Errors
    /// A VM could not be made.
    pub fn new() -> Result<Self, String> {
        let mut vm = Vm::new()?;
        let names = vm.run(Value::map().with("kind", "functions"))?;
        let functions = names
            .get("names")
            .as_list()
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        Ok(Self {
            vm,
            runner: Runner::new()?,
            functions,
            patterns: Patterns::default(),
        })
    }

    /// Measure the meta in the file at `path`.
    #[must_use]
    pub fn measure_file(&mut self, path: &Path) -> MetaResult {
        let file = path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or_default()
            .to_owned();
        match metas::read(path) {
            Ok(text) => self.measure(&file, &text),
            Err(e) => MetaResult {
                file,
                findings: vec![Finding {
                    category: Category::Read,
                    item: "can't be read".into(),
                    detail: e,
                }],
                ..MetaResult::default()
            },
        }
    }

    /// Measure the meta `file` whose text is `text`.
    pub fn measure(&mut self, file: &str, text: &str) -> MetaResult {
        let mut r = MetaResult {
            file: file.to_owned(),
            ..MetaResult::default()
        };
        let parsed = match metas::parse(text) {
            Ok(v) => v,
            Err(e) => {
                r.findings.push(Finding {
                    category: Category::Read,
                    item: read_error_kind(&e),
                    detail: e,
                });
                return r;
            }
        };
        let report = metas::report(&parsed);
        r.states = report.states;
        r.rules = report.rules;

        let mut parts = Parts::default();
        for rule in parsed.get("rules").as_list().unwrap_or_default() {
            if rule.get("disabled").as_bool() == Some(true) {
                continue;
            }
            parts.condition(rule.get("condition"));
            parts.action(rule.get("action"));
        }
        r.expressions = parts.exprs.len();
        r.chat_lines = parts.lines.len();
        r.views = parts.views.len();
        let mut found: BTreeSet<Finding> = BTreeSet::new();

        // Expressions and lines the reader cut short: what reaches the engine is not what is written.
        let mut lossy: BTreeSet<String> = BTreeSet::new();
        for e in parts.exprs.iter().chain(parts.lines.iter()) {
            if cut_unbraced(text, e) {
                lossy.insert(e.clone());
                found.insert(Finding {
                    category: Category::Lossy,
                    item: "an unbraced argument cut at its first space".into(),
                    detail: e.clone(),
                });
            }
        }

        // The runner, as the Metas tab chooses a meta.
        match self.runner.choose(metas::name_of(file), text) {
            Ok(view) => {
                if let Some(e) = view.get("error").as_str() {
                    found.insert(Finding {
                        category: Category::Runner,
                        item: "does not load".into(),
                        detail: e.to_owned(),
                    });
                }
                for u in view.get("unsupported").as_list().unwrap_or_default() {
                    let u = text_of(u);
                    if u.starts_with("expression:") {
                        // Counted below, by function or by compile error.
                        continue;
                    }
                    let item = if u.starts_with("embedded route") {
                        "embedded route".to_owned()
                    } else {
                        u.clone()
                    };
                    found.insert(Finding {
                        category: Category::Runner,
                        item,
                        detail: u,
                    });
                }
            }
            Err(e) => {
                found.insert(Finding {
                    category: Category::Runner,
                    item: "the runner failed".into(),
                    detail: e,
                });
                // A fresh runner for the next meta.
                if let Ok(fresh) = Runner::new() {
                    self.runner = fresh;
                }
            }
        }

        // Functions, by Pyreal's list.
        let mut missing: BTreeMap<String, String> = BTreeMap::new();
        for e in &parts.exprs {
            for f in functions_in(e) {
                if !self.functions.contains(&f) {
                    missing.entry(f).or_insert_with(|| e.clone());
                }
            }
        }
        for (f, e) in missing {
            found.insert(Finding {
                category: Category::Function,
                item: f,
                detail: e,
            });
        }

        // Expressions, compiled as the runner compiles them.
        if !parts.exprs.is_empty() {
            let job = Value::map().with("kind", "compile").with(
                "exprs",
                Value::List(
                    parts
                        .exprs
                        .iter()
                        .map(|e| Value::from(e.as_str()))
                        .collect(),
                ),
            );
            match self.vm.run(job) {
                Ok(out) => {
                    let errors = out.get("errors").as_list().unwrap_or_default().to_vec();
                    for (e, err) in parts.exprs.iter().zip(errors.iter()) {
                        let err = text_of(err);
                        if err.is_empty() || err.contains("is not supported") {
                            continue;
                        }
                        if lossy.contains(e) {
                            continue;
                        }
                        found.insert(Finding {
                            category: Category::Compile,
                            item: error_kind(&err),
                            detail: e.clone(),
                        });
                    }
                }
                Err(e) => {
                    found.insert(Finding {
                        category: Category::Compile,
                        item: "the engine failed".into(),
                        detail: e,
                    });
                }
            }
        }

        // Chat lines, as the runner's meta sends them.
        if !parts.lines.is_empty() {
            self.vm.host.lines.clear();
            let job = Value::map().with("kind", "chat").with(
                "lines",
                Value::List(
                    parts
                        .lines
                        .iter()
                        .map(|l| Value::from(l.as_str()))
                        .collect(),
                ),
            );
            let errors = self
                .vm
                .run(job)
                .map(|out| out.get("errors").as_list().unwrap_or_default().to_vec())
                .unwrap_or_default();
            for (i, line) in parts.lines.iter().enumerate() {
                let trace = self.vm.host.lines.remove(&(i + 1)).unwrap_or_default();
                let err = errors.get(i).map(text_of).unwrap_or_default();
                let bot = verb_of(line).is_some_and(|v| BOT_VERBS.contains(&v.as_str()));
                if let Some((name, ok)) = trace.option {
                    if !ok {
                        found.insert(Finding {
                            category: Category::Option,
                            item: name.to_ascii_lowercase(),
                            detail: line.clone(),
                        });
                    }
                    continue;
                }
                if !err.is_empty() {
                    found.insert(Finding {
                        category: Category::Command,
                        item: if bot {
                            command_key(line)
                        } else {
                            "a line the runner fails on".into()
                        },
                        detail: format!("{line} ({err})"),
                    });
                    continue;
                }
                if trace.refused_bot_word || (bot && !trace.sent && trace.ops.is_empty()) {
                    // A VTank option line is judged by its option; a UtilityBelt one, by both.
                    let opt = option_of_line(line);
                    if !opt.as_ref().is_some_and(|o| !o.starts_with("ub:")) {
                        found.insert(Finding {
                            category: Category::Command,
                            item: command_key(line),
                            detail: line.clone(),
                        });
                    }
                    if let Some(o) = opt {
                        if o.starts_with("ub:") || !option_answered(&o) {
                            found.insert(Finding {
                                category: Category::Option,
                                item: o,
                                detail: line.clone(),
                            });
                        }
                    }
                }
            }
        }

        // Options a rule sets or reads.
        for (name, how) in &parts.options {
            let answered = match *how {
                "GetOpt" => pyreal_plugin_host::automation::metawords::reads_back(name),
                _ => option_answered(name),
            };
            if !answered {
                found.insert(Finding {
                    category: Category::Option,
                    item: name.trim().to_ascii_lowercase(),
                    detail: format!("{how} {name}"),
                });
            }
        }
        // Options set or read in expressions (`vtsetsetting[name, v]`, `vtgetsetting[name]`).
        for e in &parts.exprs {
            for name in setting_names(e) {
                if !option_answered(&name) {
                    found.insert(Finding {
                        category: Category::Option,
                        item: name.to_ascii_lowercase(),
                        detail: e.clone(),
                    });
                }
            }
        }

        // Chat patterns, by the host's matcher.
        for p in &parts.patterns {
            if let Err(e) = self.patterns.get(p, false) {
                found.insert(Finding {
                    category: Category::Pattern,
                    item: "a chat pattern does not compile".into(),
                    detail: format!("{p} ({})", e.lines().next().unwrap_or_default()),
                });
            }
        }

        // Views, as the runner shows them.
        if !parts.views.is_empty() {
            let job = Value::map().with("kind", "views").with(
                "views",
                Value::List(
                    parts
                        .views
                        .iter()
                        .map(|(_, x)| Value::from(x.as_str()))
                        .collect(),
                ),
            );
            let views = self
                .vm
                .run(job)
                .map(|out| out.get("views").as_list().unwrap_or_default().to_vec())
                .unwrap_or_default();
            for ((name, _), v) in parts.views.iter().zip(views.iter()) {
                if let Some(e) = v.get("error").as_str() {
                    found.insert(Finding {
                        category: Category::View,
                        item: "a view does not read".into(),
                        detail: format!("{name}: {e}"),
                    });
                }
                for t in v.get("lossy").as_list().unwrap_or_default() {
                    found.insert(Finding {
                        category: Category::View,
                        item: format!("{} control shown as a label", text_of(t)),
                        detail: name.clone(),
                    });
                }
            }
        }

        for (item, detail) in parts.watch {
            found.insert(Finding {
                category: Category::Watch,
                item,
                detail,
            });
        }
        r.findings = found.into_iter().collect();
        r
    }
}

/// The setting names an expression passes as plain text to `vtsetsetting[...]` or
/// `vtgetsetting[...]`.
fn setting_names(e: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = e.to_ascii_lowercase();
    for f in ["vtsetsetting[", "vtgetsetting["] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(f) {
            let start = from + at + f.len();
            from = start;
            let rest = e[start..].trim_start();
            let rest = rest.strip_prefix('`').unwrap_or(rest);
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let after = rest[name.len()..].trim_start();
            if !name.is_empty() && matches!(after.chars().next(), Some(',' | ']' | '`')) {
                out.push(name);
            }
        }
    }
    out
}

/// Every meta file in `dir` (`.af` and `.met`, as Pyreal's folder lists them), by name.
#[must_use]
pub fn meta_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|f| f.to_str())
                    .is_some_and(metas::is_meta_file)
        })
        .collect();
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}
