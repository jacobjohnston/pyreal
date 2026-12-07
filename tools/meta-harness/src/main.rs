//! `meta-harness`: measures a folder of metas against Pyreal's meta runner and expression engine,
//! and runs the expression conformance table.
//!
//! ```text
//! meta-harness [--metas <folder>] [--out <folder>] [--report <file.md>] [--no-conformance]
//! ```

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match pyreal_meta_harness::parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match pyreal_meta_harness::run(&o) {
        Ok(run) => {
            let s = pyreal_meta_harness::report::summary(&run.metas);
            if o.metas.is_some() {
                println!(
                    "{} metas: {} run as written, {} blocked ({} only by command words and options)",
                    s.metas, s.clean, s.blocked, s.only_commands_and_options
                );
            }
            if let Some(c) = &run.conformance {
                let n = pyreal_meta_harness::report::conformance_counts(c);
                let get = |k: &str| n.get(k).copied().unwrap_or(0);
                println!(
                    "conformance: {} cases, {} same, {} known differences, {} different, {} errors",
                    c.len(),
                    get("pass"),
                    get("known"),
                    get("mismatch"),
                    get("error")
                );
            }
            println!("report: {}", o.out.join("report.md").display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("meta-harness: {e}");
            ExitCode::FAILURE
        }
    }
}
