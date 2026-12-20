//! `weakness-tables`: makes a weakness table from a world database in ACE's SQL form.
//!
//! ```text
//! weakness-tables --sql <dump.sql> [--sql <patch.sql>...] --era <launch|infiltration|eor>
//!     --world <name> --source <where the data came from> [--made YYYY-MM-DD]
//!     [--server <empyrean|ace>] --out <table.tsv>
//! ```

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut sql = Vec::new();
    let (mut era, mut world, mut source, mut made, mut out) =
        (None, None, None, None, None::<String>);
    let mut server = pyreal_weakness_tables::Server::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut v = || args.next();
        match a.as_str() {
            "--sql" => sql.extend(v()),
            "--era" => era = v(),
            "--world" => world = v(),
            "--source" => source = v(),
            "--made" => made = v(),
            "--out" => out = v(),
            "--server" => match v().as_deref() {
                Some("empyrean") => server = pyreal_weakness_tables::Server::Empyrean,
                Some("ace") => server = pyreal_weakness_tables::Server::Ace,
                other => {
                    eprintln!("weakness-tables: --server takes empyrean or ace, not {other:?}");
                    return ExitCode::FAILURE;
                }
            },
            other => {
                eprintln!("weakness-tables: {other} is not a switch it takes");
                return ExitCode::FAILURE;
            }
        }
    }
    let (Some(era), Some(world), Some(source), Some(out)) = (era, world, source, out) else {
        eprintln!(
            "usage: weakness-tables --sql <dump.sql>... --era <launch|infiltration|eor> \
             --world <name> --source <text> [--made YYYY-MM-DD] [--server <empyrean|ace>] \
             --out <table.tsv>"
        );
        return ExitCode::FAILURE;
    };
    if sql.is_empty() {
        eprintln!("weakness-tables: give at least one --sql");
        return ExitCode::FAILURE;
    }
    let mut w = pyreal_weakness_tables::World::default();
    w.server = server;
    for f in &sql {
        match std::fs::read(f) {
            Ok(b) => w.read(&b),
            Err(e) => {
                eprintln!("weakness-tables: {f}: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    let made = made.unwrap_or_else(today);
    let table = w.table(&world, &era, &made, &source);
    if let Err(e) = std::fs::write(&out, table.write()) {
        eprintln!("weakness-tables: {out}: {e}");
        return ExitCode::FAILURE;
    }
    println!(
        "{} statements, {} weenies, {} creatures written to {out}",
        w.statements,
        w.weenies.len(),
        table.rows.len()
    );
    ExitCode::SUCCESS
}

/// Today in UTC, `YYYY-MM-DD`.
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
