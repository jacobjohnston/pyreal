//! The doorway points of the dungeon routes the route maker saved, kept beside them in the routes
//! folder's `.rynthai-routes.json` (RynthAi's `DunRouteSidecar`). The route maker lines points up
//! in front of and beyond a narrow opening, and the walk goes through those tight. A `.nav` file has
//! no field for that and stays VTank's format, so the list holds each route's file name, its
//! SHA-256 when it was saved, the dungeon's landblock, its point count and which points are
//! doorways. A route loaded from a file that is in the list, unchanged, gets its doorway points
//! back. An edited file gets none, and a route the route maker did not write is never touched. A
//! missing or broken list only means no doorways. Each save replaces its route's entry and drops
//! the entries whose file is gone.

use std::path::Path;

use pyreal_automation::{Route, Waypoint};
use pyreal_client_runtime::platform::files;
use sha2::{Digest, Sha256};

/// The list's file name in the routes folder.
pub const FILE_NAME: &str = ".rynthai-routes.json";
/// The version written.
pub const VERSION: i64 = 1;
/// A list longer than this is ignored (it holds a few hundred bytes a route).
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

/// One route the route maker wrote (`DunRouteSidecar.Entry`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Entry {
    pub file: String,
    /// Lower-case hex.
    pub sha256: String,
    pub landblock: u16,
    pub points: usize,
    pub doorways: Vec<usize>,
}

/// The SHA-256 of `bytes` in lower-case hex (`Hash`).
#[must_use]
pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The entries of a list's text (`Parse`): an entry with a wrong field is skipped, and anything
/// else wrong gives none. The second half says what was wrong.
#[must_use]
pub fn parse(bytes: &[u8]) -> (Vec<Entry>, Option<String>) {
    if bytes.is_empty() {
        return (Vec::new(), None);
    }
    let root: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => {
            return (
                Vec::new(),
                Some(format!("{FILE_NAME} is corrupt ({e}): ignored")),
            )
        }
    };
    let Some(routes) = root.get("routes").and_then(serde_json::Value::as_array) else {
        return (
            Vec::new(),
            Some(format!("{FILE_NAME} isn't RynthAi's route list: ignored")),
        );
    };
    let mut list = Vec::new();
    let mut skipped = 0;
    for r in routes {
        match entry_of(r) {
            Some(e) => list.push(e),
            None => skipped += 1,
        }
    }
    let problem =
        (skipped > 0).then(|| format!("{FILE_NAME}: {skipped} entry(ies) not understood, skipped"));
    (list, problem)
}

/// One entry, `None` with a field missing or wrong (`TryEntry`).
fn entry_of(r: &serde_json::Value) -> Option<Entry> {
    let file = r.get("file")?.as_str()?.to_owned();
    let sha256 = r.get("sha256")?.as_str()?.to_lowercase();
    let landblock = u16::from_str_radix(r.get("landblock")?.as_str()?, 16).ok()?;
    let points = usize::try_from(r.get("points")?.as_i64()?).ok()?;
    let mut doorways = Vec::new();
    for i in r.get("doorways")?.as_array()? {
        let k = usize::try_from(i.as_i64()?).ok()?;
        if k >= points {
            return None;
        }
        doorways.push(k);
    }
    (!file.is_empty() && sha256.len() == 64).then_some(Entry {
        file,
        sha256,
        landblock,
        points,
        doorways,
    })
}

/// The entries in `dir`'s list, none when there is no list (`Read`). The second half says why a
/// list that is there was not read.
#[must_use]
pub fn read(dir: &Path) -> (Vec<Entry>, Option<String>) {
    let path = dir.join(FILE_NAME);
    if !files::exists(&path) {
        return (Vec::new(), None);
    }
    match files::read(&path) {
        Ok(b) if b.len() > MAX_BYTES => (
            Vec::new(),
            Some(format!(
                "{FILE_NAME} is over {} MB: ignored",
                MAX_BYTES / 1024 / 1024
            )),
        ),
        Ok(b) => parse(&b),
        Err(e) => (
            Vec::new(),
            Some(format!("{FILE_NAME} couldn't be read ({e}): ignored")),
        ),
    }
}

/// The list's text, indented as RynthAi writes it (`Write`).
#[must_use]
pub fn write(list: &[Entry]) -> String {
    let q = |s: &str| serde_json::Value::from(s).to_string();
    let mut out = String::from("{\n");
    out.push_str(&format!(
        "  \"about\": {},\n",
        q("RynthAi's dungeon route maker: the doorway points of the routes it saved here (/ra dunroute, /ra dunpatrol-save). Not a nav file.")
    ));
    out.push_str(&format!("  \"version\": {VERSION},\n"));
    if list.is_empty() {
        out.push_str("  \"routes\": []\n}");
        return out;
    }
    out.push_str("  \"routes\": [\n");
    for (k, e) in list.iter().enumerate() {
        let doorways = if e.doorways.is_empty() {
            "[]".to_owned()
        } else {
            let items: Vec<String> = e.doorways.iter().map(|i| format!("        {i}")).collect();
            format!("[\n{}\n      ]", items.join(",\n"))
        };
        out.push_str(&format!(
            "    {{\n      \"file\": {},\n      \"sha256\": {},\n      \"landblock\": {},\n      \"points\": {},\n      \"doorways\": {doorways}\n    }}{}\n",
            q(&e.file),
            q(&e.sha256),
            q(&format!("{:04X}", e.landblock)),
            e.points,
            if k + 1 < list.len() { "," } else { "" }
        ));
    }
    out.push_str("  ]\n}");
    out
}

/// Records the route just written to `dir`/`file` as `bytes`, with `points` points of which
/// `doorways` are doorways (`Record`): its entry replaces any of that name (any case), entries
/// whose file is gone are dropped, and the list is kept in name order.
///
/// # Errors
/// The list could not be written (the route itself is saved, and runs from its file without
/// doorway points).
pub fn record(
    dir: &Path,
    file: &str,
    bytes: &[u8],
    landblock: u16,
    points: usize,
    doorways: Vec<usize>,
) -> Result<Option<String>, String> {
    let (mut list, problem) = read(dir);
    let problem = problem.map(|p| format!("{p} (written again)"));
    list.retain(|e| {
        !e.file.eq_ignore_ascii_case(file)
            && super::files::stays_inside(&e.file)
            && files::exists(&dir.join(&e.file))
    });
    list.push(Entry {
        file: file.to_owned(),
        sha256: hash(bytes),
        landblock,
        points,
        doorways,
    });
    list.sort_by(|a, b| {
        a.file
            .to_uppercase()
            .cmp(&b.file.to_uppercase())
            .then_with(|| a.file.cmp(&b.file))
    });
    super::files::layout::write_file(&dir.join(FILE_NAME), write(&list).as_bytes())
        .map_err(|e| format!("{FILE_NAME} couldn't be written ({e})"))?;
    Ok(problem)
}

/// The entry for route file `file` in `dir`, read as `bytes` with `points` points, when the
/// route maker wrote it and it is unchanged (`Match`). The line says why one in the list does not
/// match, or why the list could not be read. With neither it is no route of the route maker's.
#[must_use]
pub fn find(
    dir: &Path,
    file: &str,
    bytes: &[u8],
    points: usize,
) -> (Option<Entry>, Option<String>) {
    if points == 0 || !files::exists(&dir.join(FILE_NAME)) {
        return (None, None);
    }
    let (entries, problem) = read(dir);
    let Some(e) = entries
        .into_iter()
        .find(|e| e.file.eq_ignore_ascii_case(file))
    else {
        return (
            None,
            problem.map(|p| format!("DunRoute: {p}; '{file}' runs without doorway points")),
        );
    };
    if hash(bytes) != e.sha256 {
        return (None, Some(format!("DunRoute: '{file}' was changed since the route maker saved it: its doorway points aren't restored (it runs with the ordinary point reach)")));
    }
    if e.points != points {
        return (None, Some(format!("DunRoute: '{file}' has {points} points, the route maker saved {}: its doorway points aren't restored", e.points)));
    }
    (Some(e), None)
}

/// The entry's doorway flags put back on `route`'s walked points (`Apply`): how many.
pub fn apply(route: &mut Route, e: &Entry) -> usize {
    let mut n = 0;
    for &i in &e.doorways {
        if let Some(p) = route.points.get_mut(i) {
            if let Waypoint::Walk(at) = *p {
                *p = Waypoint::Doorway(at);
                n += 1;
            } else if matches!(p, Waypoint::Doorway(_)) {
                n += 1;
            }
        }
    }
    n
}

/// Route file `file` in `dir`, read as `bytes` into `route`, with its doorway points put back
/// when the route maker saved it unchanged, and the line for the log if there is one.
pub fn restore(dir: &Path, file: &str, bytes: &[u8], route: &mut Route) -> Option<String> {
    match find(dir, file, bytes, route.points.len()) {
        (Some(e), _) => {
            let n = apply(route, &e);
            Some(format!(
                "DunRoute: '{file}': {n} doorway point(s) restored (saved by the route maker in dungeon {:04X})",
                e.landblock
            ))
        }
        (None, line) => line,
    }
}

#[cfg(test)]
#[path = "dun_sidecar_tests.rs"]
mod tests;
