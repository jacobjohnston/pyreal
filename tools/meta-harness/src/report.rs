//! The harness's report: a markdown page ranked by what blocks the most metas, and tab-separated
//! tables of every meta, every finding and every conformance case.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::conform::{CaseResult, Outcome, KNOWN};
use crate::corpus::{Category, MetaResult};

/// One item of the ranking: a function, a command, an option ... and the metas it is found in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rank {
    pub category: Category,
    pub item: String,
    /// The metas it is in, by file name.
    pub metas: BTreeSet<String>,
    /// An example of it.
    pub example: String,
}

/// The findings of `results` grouped by category and item, the item in the most metas first.
#[must_use]
pub fn ranking(results: &[MetaResult], only: Option<Category>) -> Vec<Rank> {
    let mut by: BTreeMap<(Category, String), Rank> = BTreeMap::new();
    for r in results {
        for f in &r.findings {
            if only.is_some_and(|c| c != f.category) {
                continue;
            }
            let e = by
                .entry((f.category, f.item.clone()))
                .or_insert_with(|| Rank {
                    category: f.category,
                    item: f.item.clone(),
                    metas: BTreeSet::new(),
                    example: f.detail.clone(),
                });
            e.metas.insert(r.file.clone());
        }
    }
    let mut out: Vec<Rank> = by.into_values().collect();
    out.sort_by(|a, b| {
        b.metas
            .len()
            .cmp(&a.metas.len())
            .then(a.category.cmp(&b.category))
            .then(a.item.cmp(&b.item))
    });
    out
}

/// The headline numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub metas: usize,
    pub read: usize,
    pub loaded: usize,
    pub clean: usize,
    pub blocked: usize,
    /// Metas with a blocking finding of each category.
    pub by_category: BTreeMap<Category, usize>,
    /// Blocked metas whose only blocking findings are command words and options.
    pub only_commands_and_options: usize,
    pub expressions: usize,
    pub chat_lines: usize,
    /// Metas that open a view.
    pub with_views: usize,
}

/// The headline numbers of `results`.
#[must_use]
pub fn summary(results: &[MetaResult]) -> Summary {
    let mut s = Summary {
        metas: results.len(),
        ..Summary::default()
    };
    for r in results {
        let cats: BTreeSet<Category> = r.findings.iter().map(|f| f.category).collect();
        if !cats.contains(&Category::Read) {
            s.read += 1;
            if !r
                .findings
                .iter()
                .any(|f| f.category == Category::Runner && f.item == "does not load")
            {
                s.loaded += 1;
            }
        }
        for c in &cats {
            *s.by_category.entry(*c).or_default() += 1;
        }
        if r.blocked() {
            s.blocked += 1;
            if cats
                .iter()
                .filter(|c| c.blocks())
                .all(|c| matches!(c, Category::Command | Category::Option))
            {
                s.only_commands_and_options += 1;
            }
        } else {
            s.clean += 1;
        }
        s.expressions += r.expressions;
        s.chat_lines += r.chat_lines;
        if r.views > 0 {
            s.with_views += 1;
        }
    }
    s
}

fn md(s: &str, max: usize) -> String {
    let one: String = s.replace(['\r', '\n', '\t'], " ");
    let cut: String = if one.chars().count() > max {
        let mut t: String = one.chars().take(max).collect();
        t.push('…');
        t
    } else {
        one
    };
    cut.replace('|', "\\|").replace('`', "'")
}

fn tsv(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

fn examples(metas: &BTreeSet<String>, n: usize) -> String {
    let mut v: Vec<&str> = metas.iter().map(String::as_str).take(n).collect();
    if metas.len() > n {
        v.push("…");
    }
    md(&v.join(", "), 200)
}

/// What the host's command reader says of `line` typed by the player: "answered", or its
/// refusal's first sentence.
#[must_use]
pub fn typed_answer(line: &str) -> String {
    let Some(verb) = crate::vm::verb_of(line) else {
        return String::new();
    };
    let words: Vec<String> = line.split_whitespace().skip(1).map(str::to_owned).collect();
    match pyreal_plugin_host::botwords::read(&verb, &words) {
        Ok(pyreal_plugin_host::botwords::Word::MetaLine(_)) => "not answered".into(),
        Ok(_) => "answered".into(),
        Err(e) if e.starts_with("The client's automation doesn't answer") => "not answered".into(),
        Err(e) => e.split(". ").next().unwrap_or_default().to_owned(),
    }
}

fn percent(n: usize, of: usize) -> String {
    if of == 0 {
        return "0%".into();
    }
    let p = n.saturating_mul(1000) / of;
    format!("{}.{}%", p / 10, p % 10)
}

/// A further column of a ranking table: its title and each row's cell.
type Column<'a> = (&'a str, &'a dyn Fn(&Rank) -> String);

fn ranking_table(
    out: &mut String,
    ranks: &[Rank],
    total: usize,
    limit: usize,
    with_category: bool,
    extra: Option<Column<'_>>,
) {
    if ranks.is_empty() {
        out.push_str("None.\n\n");
        return;
    }
    let mut head = vec!["#"];
    if with_category {
        head.push("Kind");
    }
    head.extend(["What", "Metas", "Share"]);
    if let Some((title, _)) = extra {
        head.push(title);
    }
    head.extend(["Example", "Metas, for example"]);
    let _ = writeln!(out, "| {} |", head.join(" | "));
    let _ = writeln!(out, "|{}", "---|".repeat(head.len()));
    for (i, r) in ranks.iter().take(limit).enumerate() {
        let n = r.metas.len();
        let mut row = vec![(i + 1).to_string()];
        if with_category {
            row.push(r.category.name().to_owned());
        }
        row.extend([md(&r.item, 80), n.to_string(), percent(n, total)]);
        if let Some((_, f)) = extra {
            row.push(md(&f(r), 60));
        }
        row.extend([md(&r.example, 90), examples(&r.metas, 3)]);
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
    if ranks.len() > limit {
        let _ = writeln!(out, "\n{} more in `findings.tsv`.", ranks.len() - limit);
    }
    out.push('\n');
}

/// The conformance numbers: passes, known differences, mismatches, errors.
#[must_use]
pub fn conformance_counts(results: &[CaseResult]) -> BTreeMap<&'static str, usize> {
    let mut m = BTreeMap::new();
    for r in results {
        let k = match r.outcome {
            Outcome::Pass => "pass",
            Outcome::Known(_) => "known",
            Outcome::Mismatch => "mismatch",
            Outcome::Error => "error",
        };
        *m.entry(k).or_default() += 1;
    }
    m
}

fn conformance_section(out: &mut String, results: &[CaseResult]) {
    let c = conformance_counts(results);
    let get = |k: &str| c.get(k).copied().unwrap_or(0);
    let truth = results.iter().filter(|r| r.truth_as_text).count();
    let _ = writeln!(
        out,
        "## Expression conformance\n\n{} cases from `tools/meta-harness/conformance.tsv` (RynthAi's \
         answers, mostly from its own expression tests), run through Pyreal's `dereth.expr` with the \
         harness's made-up world.\n\n| Outcome | Cases |\n|---|---|\n| Same answer | {} |\n| Known \
         difference, for the developer to decide | {} |\n| Different answer | {} |\n| Pyreal \
         raised an error | {} |\n\n{truth} of the same answers are Pyreal's true or false where \
         RynthAi says 1 or 0 (a ChatExpr prints True or False on Pyreal).\n",
        results.len(),
        get("pass"),
        get("known"),
        get("mismatch"),
        get("error")
    );
    out.push_str("### Known differences (needs the Pyreal author's decision)\n\n");
    for (k, what) in KNOWN {
        let rows: Vec<&CaseResult> = results
            .iter()
            .filter(|r| r.case.known.as_deref() == Some(*k))
            .collect();
        let differing = rows
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Known(_)))
            .count();
        let _ = writeln!(
            out,
            "- **{k}**: {what}. {differing} of its {} rows differ{}.",
            rows.len(),
            if differing == 0 && !rows.is_empty() {
                " (none now: it may have been settled)"
            } else {
                ""
            }
        );
    }
    out.push('\n');
    let known: Vec<&CaseResult> = results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Known(_)))
        .collect();
    if !known.is_empty() {
        out.push_str("| Difference | Expression | RynthAi | Pyreal |\n|---|---|---|---|\n");
        for r in known {
            let _ = writeln!(
                out,
                "| {} | `{}` | {} | {} |",
                r.case.known.as_deref().unwrap_or_default(),
                r.case.expr.replace('`', "'").replace('|', "\\|"),
                md(&r.case.rynth, 40),
                md(&r.pyreal, 60)
            );
        }
        out.push('\n');
    }
    for (title, want) in [
        ("Different answers", Outcome::Mismatch),
        ("Pyreal raised an error", Outcome::Error),
    ] {
        let rows: Vec<&CaseResult> = results.iter().filter(|r| r.outcome == want).collect();
        let _ = writeln!(out, "### {title} ({})\n", rows.len());
        if rows.is_empty() {
            out.push_str("None.\n\n");
            continue;
        }
        out.push_str(
            "| Group | Setup | Expression | RynthAi | Pyreal | Note |\n|---|---|---|---|---|---|\n",
        );
        for r in rows {
            let _ = writeln!(
                out,
                "| {} | {} | `{}` | {} | {} | {} |",
                r.case.group,
                md(&r.case.setup.join(" ; "), 50),
                r.case.expr.replace('`', "'").replace('|', "\\|"),
                md(&r.case.rynth, 40),
                md(&r.pyreal, 70),
                md(&r.case.note, 60)
            );
        }
        out.push('\n');
    }
}

/// The report page. `label` names the folder measured (or says none was); `conformance` is the
/// conformance run, when it ran.
#[must_use]
pub fn markdown(label: &str, results: &[MetaResult], conformance: Option<&[CaseResult]>) -> String {
    let mut out = String::new();
    let s = summary(results);
    let _ = writeln!(
        out,
        "# Meta parity: what Pyreal can't do with {label}\n\nMade by the meta parity harness \
         (`cargo run --profile test-release -p pyreal-meta-harness -- --metas <folder>`), which \
         loads each meta through Pyreal's own reader and meta runner (`pyreal.metas_runner`), compiles \
         its expressions with Pyreal's engine (`dereth.expr`), sends its chat lines as the runner's \
         meta sends them, lays out its views as the runner shows them and compiles its chat patterns \
         with the host's matcher. Nothing ran against a game.\n"
    );
    if results.is_empty() {
        out.push_str("No metas were measured (no folder was given, or it holds none).\n\n");
    } else {
        let t = s.metas;
        let cat = |c: Category| s.by_category.get(&c).copied().unwrap_or(0);
        let rows: Vec<(String, usize)> = vec![
            ("Measured".into(), t),
            ("Read by Pyreal's reader".into(), s.read),
            ("Loaded by Pyreal's runner".into(), s.loaded),
            (
                "**Run as written** (nothing below blocks them)".into(),
                s.clean,
            ),
            ("Blocked".into(), s.blocked),
            (
                "… only by command words and options".into(),
                s.only_commands_and_options,
            ),
            ("Do not read at all".into(), cat(Category::Read)),
            (
                "Have a part the reader reads otherwise than it is written".into(),
                cat(Category::Lossy),
            ),
            (
                "Send a command word nothing answers".into(),
                cat(Category::Command),
            ),
            (
                "Set or read an option nothing takes".into(),
                cat(Category::Option),
            ),
            (
                "Call an expression function Pyreal lacks".into(),
                cat(Category::Function),
            ),
            (
                "Have an expression that does not compile".into(),
                cat(Category::Compile),
            ),
            (
                "Have a part the runner can't carry".into(),
                cat(Category::Runner),
            ),
            (
                "Have a chat pattern that does not compile".into(),
                cat(Category::Pattern),
            ),
            ("Open a view".into(), s.with_views),
            (
                "… shown only in part (not blocking)".into(),
                cat(Category::View),
            ),
            (
                "Use something the runner may not wire (not blocking, see Watch)".into(),
                cat(Category::Watch),
            ),
        ];
        out.push_str("## Headline\n\n| | Metas | Share |\n|---|---|---|\n");
        for (what, n) in rows {
            let _ = writeln!(out, "| {what} | {n} | {} |", percent(n, t));
        }
        let _ = writeln!(
            out,
            "\n{} expressions and {} chat lines were measured (each counted once per meta). A meta \
             that does not read is measured no further, so the counts below leave out what the {} \
             unread metas ask.\n",
            s.expressions,
            s.chat_lines,
            cat(Category::Read)
        );
        out.push_str(
            "## Top blockers\n\nEverything that blocks a meta, ranked by how many metas it blocks. A \
             meta is counted once per item.\n\n",
        );
        let blocking: Vec<Rank> = ranking(results, None)
            .into_iter()
            .filter(|r| r.category.blocks())
            .collect();
        ranking_table(&mut out, &blocking, t, 40, true, None);
        let typed = |r: &Rank| typed_answer(&r.example);
        for (c, title, text) in [
            (
                Category::Command,
                "Command words nothing answers",
                "Chat lines (and `chatbox[...]` lines) a meta sends that the runner gives to no one: \
                 its engine takes only `/vt opt set` (and `/mt opt set`), and the host refuses a bot's \
                 command word sent to the world. Grouped by their first words. \"When typed\" is what \
                 the host's command reader (`botwords::read`) says of the example line typed by the \
                 player.",
            ),
            (
                Category::Option,
                "Options nothing takes",
                "VTank option names (by `SetOpt`, `GetOpt`, `/vt opt set`, `vtsetsetting[...]`) the \
                 host's `automation.set_option` does not take, and UtilityBelt's options \
                 (`ub:<name>`, by `/ub opt`).",
            ),
            (
                Category::Function,
                "Expression functions Pyreal lacks",
                "Names called in an expression (backtick templates included) that `dereth.expr` has \
                 no function for. The meta's load refuses the expression.",
            ),
            (
                Category::Compile,
                "Expressions that do not compile",
                "For a reason other than a missing function, by the engine's message.",
            ),
            (
                Category::Lossy,
                "Read otherwise than written",
                "An unbraced argument (`Expr a b c`) the reader cut at its first space, so the \
                 expression that reaches the engine is only its first word.",
            ),
            (
                Category::Runner,
                "Parts the runner can't carry",
                "What `pyreal.metas_runner` listed as \"can't run this part\" when the meta was chosen, \
                 expressions aside.",
            ),
            (
                Category::Pattern,
                "Chat patterns that do not compile",
                "ChatMatch and ChatCapture patterns the host's matcher refuses.",
            ),
            (
                Category::Read,
                "Files that do not read",
                "By Pyreal's reader, by its message (quoted names left out).",
            ),
            (
                Category::View,
                "Views",
                "Views that do not read, and controls shown only as a label naming their kind. Not \
                 blocking.",
            ),
            (
                Category::Watch,
                "Watch",
                "Uses of what the compare note found the runner does not wire (`NeedToBuff`; a \
                 `SetOpt` value that is an expression). Counted from the files: the harness can't see \
                 whether the runner answers them. Not blocking.",
            ),
        ] {
            let ranks = ranking(results, Some(c));
            let kinds = if ranks.len() == 1 { "kind" } else { "kinds" };
            let _ = writeln!(out, "## {title} ({} {kinds})\n\n{text}\n", ranks.len());
            let extra: Option<Column<'_>> =
                (c == Category::Command).then_some(("When typed", &typed as &dyn Fn(&Rank) -> String));
            ranking_table(&mut out, &ranks, t, 60, false, extra);
        }
    }
    if let Some(c) = conformance {
        conformance_section(&mut out, c);
    }
    out
}

/// One row per meta.
#[must_use]
pub fn metas_tsv(results: &[MetaResult]) -> String {
    let mut out = String::from(
        "file\tstates\trules\texpressions\tchat_lines\tviews\tblocked\tread\tlossy\trunner\tfunction\tcompile\tcommand\toption\tpattern\tview\twatch\n",
    );
    for r in results {
        let count = |c: Category| r.findings.iter().filter(|f| f.category == c).count();
        let _ = write!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            tsv(&r.file),
            r.states,
            r.rules,
            r.expressions,
            r.chat_lines,
            r.views,
            if r.blocked() { "yes" } else { "no" }
        );
        for c in Category::ALL {
            let _ = write!(out, "\t{}", count(c));
        }
        out.push('\n');
    }
    out
}

/// One row per finding.
#[must_use]
pub fn findings_tsv(results: &[MetaResult]) -> String {
    let mut out = String::from("file\tcategory\tblocks\titem\tdetail\n");
    for r in results {
        for f in &r.findings {
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                tsv(&r.file),
                f.category.name(),
                if f.category.blocks() { "yes" } else { "no" },
                tsv(&f.item),
                tsv(&f.detail)
            );
        }
    }
    out
}

/// One row per conformance case.
#[must_use]
pub fn conformance_tsv(results: &[CaseResult]) -> String {
    let mut out = String::from(
        "line\tgroup\tsetup\texpression\trynth\tpyreal\tpyreal_type\toutcome\tknown\n",
    );
    for r in results {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.case.line,
            tsv(&r.case.group),
            tsv(&r.case.setup.join(" ~then~ ")),
            tsv(&r.case.expr),
            tsv(&r.case.rynth),
            tsv(&r.pyreal),
            r.kind,
            r.outcome.name(),
            r.case.known.as_deref().unwrap_or_default()
        );
    }
    out
}
