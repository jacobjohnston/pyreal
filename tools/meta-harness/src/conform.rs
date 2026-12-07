//! The expression conformance table (`conformance.tsv`): expressions with the answer RynthAi's
//! expression engine gives, run through Pyreal's engine, each case's outcome.
//!
//! The table's answers are RynthAi's (RynthSuite `rc/2026.11.next`, `ExpressionEngine.cs`), most
//! taken from the cases of its own tests (`ExpressionTests.cs`), with the same made-up world for the
//! cases that read the game ([`crate::vm::World`]). A row marked with a known difference is one where
//! the two engines are known to disagree and the developer is to decide which is right: when the
//! answers differ it is listed under that difference, not as a failure.

use crate::vm::Vm;
use pyreal_plugin_api::Value;

/// The table the harness ships.
pub const TABLE: &str = include_str!("../conformance.tsv");

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// The table's line, from 1.
    pub line: usize,
    pub group: String,
    /// Expressions run first, in the same variables.
    pub setup: Vec<String>,
    pub expr: String,
    /// RynthAi's answer.
    pub rynth: String,
    /// The known difference the row shows, if any.
    pub known: Option<String>,
    pub note: String,
}

/// How a case came out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// The same answer.
    Pass,
    /// A different answer on a row of a known difference: for the developer to decide.
    Known(String),
    /// A different answer.
    Mismatch,
    /// Pyreal's engine raised (it does not compile or failed running).
    Error,
}

impl Outcome {
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Pass => "pass",
            Self::Known(_) => "known",
            Self::Mismatch => "mismatch",
            Self::Error => "error",
        }
    }
}

/// One case run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseResult {
    pub case: Case,
    /// Pyreal's answer as a ChatExpr would say it, or its error.
    pub pyreal: String,
    /// Pyreal's value's Lua type (`boolean`, `number`, `string`, ...), or `error`.
    pub kind: String,
    /// Pyreal answered true or false where RynthAi answers 1 or 0, and the two agree.
    pub truth_as_text: bool,
    pub setup_error: Option<String>,
    pub outcome: Outcome,
}

/// The known differences, with what each is, for the report.
pub const KNOWN: &[(&str, &str)] = &[
    (
        "regex-order",
        "`a#b`: RynthAi matches text a against pattern b (an unquoted pattern read raw); Pyreal takes \
         the left side as the pattern",
    ),
    (
        "text-equality-case",
        "`==` and `!=` on text: RynthAi ignores case; Pyreal compares exactly",
    ),
];

fn cell(s: &str) -> String {
    match s {
        "-" => String::new(),
        "<empty>" => String::new(),
        s => s.to_owned(),
    }
}

/// The table's rows. A row is `group<TAB>setup<TAB>expression<TAB>rynth<TAB>known<TAB>note`; `-` is
/// an empty cell, `<empty>` the empty text, setups are joined by ` ~then~ `, and a line starting
/// with `#` is a comment.
///
/// # Errors
/// A row without its cells, or naming a known difference that isn't one.
pub fn parse(text: &str) -> Result<Vec<Case>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() < 4 {
            return Err(format!(
                "line {}: {} cells, not at least 4",
                i + 1,
                cells.len()
            ));
        }
        let known = cells.get(4).map(|k| cell(k)).filter(|k| !k.is_empty());
        if let Some(k) = &known {
            if !KNOWN.iter().any(|(n, _)| n == k) {
                return Err(format!("line {}: {k} is not a known difference", i + 1));
            }
        }
        let setup = cell(cells[1]);
        out.push(Case {
            line: i + 1,
            group: cells[0].to_owned(),
            setup: if setup.is_empty() {
                Vec::new()
            } else {
                setup.split(" ~then~ ").map(str::to_owned).collect()
            },
            expr: cell(cells[2]),
            rynth: cell(cells[3]),
            known,
            note: cells.get(5).map(|n| cell(n)).unwrap_or_default(),
        });
    }
    Ok(out)
}

/// The outcome of one case from Pyreal's answer.
#[must_use]
pub fn judge(case: &Case, ok: bool, text: &str, kind: &str) -> (Outcome, bool) {
    let normal = match (kind, text) {
        ("boolean", "True") => "1",
        ("boolean", "False") => "0",
        _ => text,
    };
    let same = ok && normal == case.rynth;
    let truth = same && kind == "boolean";
    let outcome = if same {
        Outcome::Pass
    } else if let Some(k) = &case.known {
        Outcome::Known(k.clone())
    } else if ok {
        Outcome::Mismatch
    } else {
        Outcome::Error
    };
    (outcome, truth)
}

/// Run every case through Pyreal's engine.
///
/// # Errors
/// The VM failed.
pub fn run(vm: &mut Vm, cases: &[Case]) -> Result<Vec<CaseResult>, String> {
    let job = Value::map().with("kind", "eval").with(
        "cases",
        Value::List(
            cases
                .iter()
                .map(|c| {
                    Value::map().with("expr", c.expr.as_str()).with(
                        "setup",
                        Value::List(c.setup.iter().map(|s| Value::from(s.as_str())).collect()),
                    )
                })
                .collect(),
        ),
    );
    let out = vm.run(job)?;
    let results = out.get("results").as_list().unwrap_or_default();
    Ok(cases
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let r = results.get(i).cloned().unwrap_or(Value::Nil);
            let ok = r.get("ok").as_bool().unwrap_or(false);
            let text = r.get("text").as_str().unwrap_or_default().to_owned();
            let kind = r.get("type").as_str().unwrap_or("error").to_owned();
            let (outcome, truth_as_text) = judge(c, ok, &text, &kind);
            CaseResult {
                case: c.clone(),
                pyreal: text,
                kind,
                truth_as_text,
                setup_error: r.get("setup_error").as_str().map(str::to_owned),
                outcome,
            }
        })
        .collect())
}
