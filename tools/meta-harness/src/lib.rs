//! The meta parity harness: loads a folder of metas through Pyreal's own meta runner and
//! expression engine and reports what they ask that Pyreal cannot do, and runs an expression
//! conformance table against the engine.
//!
//! **Depends on** `pyreal-plugin-api` (values and the engine boundary), `pyreal-plugin-host` (the
//! meta readers, the command words, the option names and the patterns) and `pyreal-plugin-lua` (the
//! Luau engine with `dereth.meta`, `dereth.expr` and `pyreal.metas_runner`). **Used by** nothing: it
//! is run by hand (`cargo run -p pyreal-meta-harness -- --metas <folder>`).
//!
//! **Must never** hold anyone's metas: it reads whatever folder it is given and writes its report
//! outside the repository; its tests use small metas written for them. It needs no game, window or
//! platform call.
//!
//! [`vm`] is Pyreal's VM over a host of the harness's own, [`corpus`] measures one meta into
//! findings, [`conform`] runs the conformance table (`conformance.tsv`), and [`report`] writes the
//! page and tables. Every answer is Pyreal's code's: the harness holds no list of what Pyreal lacks,
//! so a function, command word or option Pyreal gains stops being reported without a change here.

pub mod conform;
pub mod corpus;
pub mod report;
pub mod vm;

#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

/// What a run is asked to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The folder of metas to measure; none measures no metas.
    pub metas: Option<PathBuf>,
    /// Where the report and tables go.
    pub out: PathBuf,
    /// Also write the report page here.
    pub report: Option<PathBuf>,
    /// Run the conformance table.
    pub conformance: bool,
}

/// Read the command line (without the program's name).
///
/// # Errors
/// A switch it does not take, or one missing its value.
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        out: PathBuf::from("target").join("meta-harness"),
        conformance: true,
        ..Options::default()
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{a} takes a value"))
        };
        match a.as_str() {
            "--metas" => o.metas = Some(PathBuf::from(value()?)),
            "--out" => o.out = PathBuf::from(value()?),
            "--report" => o.report = Some(PathBuf::from(value()?)),
            "--no-conformance" => o.conformance = false,
            "--help" | "-h" => return Err(USAGE.to_owned()),
            other => {
                return Err(format!(
                    "{other} is not a switch meta-harness takes\n{USAGE}"
                ))
            }
        }
    }
    Ok(o)
}

/// How to run it.
pub const USAGE: &str = "meta-harness [--metas <folder>] [--out <folder>] [--report <file.md>] \
                         [--no-conformance]";

/// What a run found.
#[derive(Debug, Clone)]
pub struct Run {
    pub metas: Vec<corpus::MetaResult>,
    pub conformance: Option<Vec<conform::CaseResult>>,
    pub page: String,
}

/// Measure the metas in `dir`.
///
/// # Errors
/// A VM could not be made.
pub fn measure_folder(dir: &Path) -> Result<Vec<corpus::MetaResult>, String> {
    let mut h = corpus::Harness::new()?;
    Ok(corpus::meta_files(dir)
        .iter()
        .map(|p| h.measure_file(p))
        .collect())
}

/// Do what `o` asks and write the report and tables into `o.out`.
///
/// # Errors
/// A VM could not be made, the table does not read, or a file can't be written.
pub fn run(o: &Options) -> Result<Run, String> {
    let metas = match &o.metas {
        Some(dir) => {
            if !dir.is_dir() {
                return Err(format!("{} is not a folder", dir.display()));
            }
            measure_folder(dir)?
        }
        None => Vec::new(),
    };
    let conformance = if o.conformance {
        let cases = conform::parse(conform::TABLE)?;
        let mut vm = vm::Vm::new()?;
        Some(conform::run(&mut vm, &cases)?)
    } else {
        None
    };
    let label = o.metas.as_ref().map_or_else(
        || "no folder of metas".to_owned(),
        |d| {
            format!(
                "the {} metas in `{}`",
                metas.len(),
                d.file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or("the folder")
            )
        },
    );
    let page = report::markdown(&label, &metas, conformance.as_deref());
    let write = |p: &Path, text: &str| {
        std::fs::write(p, text).map_err(|e| format!("{} can't be written: {e}", p.display()))
    };
    std::fs::create_dir_all(&o.out)
        .map_err(|e| format!("{} can't be made: {e}", o.out.display()))?;
    write(&o.out.join("report.md"), &page)?;
    if o.metas.is_some() {
        write(&o.out.join("metas.tsv"), &report::metas_tsv(&metas))?;
        write(&o.out.join("findings.tsv"), &report::findings_tsv(&metas))?;
    }
    if let Some(c) = &conformance {
        write(&o.out.join("conformance.tsv"), &report::conformance_tsv(c))?;
    }
    if let Some(p) = &o.report {
        write(p, &page)?;
    }
    Ok(Run {
        metas,
        conformance,
        page,
    })
}
