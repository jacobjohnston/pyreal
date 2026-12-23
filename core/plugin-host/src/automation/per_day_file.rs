//! Keep # per day's pickups in the character's `loot_per_day.json`, in RynthAi's own format
//! (`LootPerDayStore.cs`), so a copy of RynthAi's counts goes on here:
//! `{"version":1,"rules":{"Treasure Maps":[{"at":"2026-11-22T10:00:00Z","n":1}]}}`.

use pyreal_automation::clock::{format_utc, parse_utc};
use pyreal_automation::rynth_loot::per_day::{PerDay, Pick};

/// The file's name, in the character's folder.
pub const FILE_NAME: &str = "loot_per_day.json";

/// The most units one pickup in the file counts for, so a rule's pickups add up in a `u32`.
const MOST_UNITS: u32 = 100_000;

/// The pickups kept at `path`, none when it isn't there. A file that does not read is kept beside
/// itself, for the counts from now on are written over it.
///
/// # Errors
/// It is there and does not read.
pub fn load(path: &std::path::Path, now_ms: u64) -> Result<PerDay, String> {
    use pyreal_client_runtime::platform::files;
    if !files::exists(path) {
        return Ok(PerDay::default());
    }
    files::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|t| read(&t, now_ms))
        .inspect_err(|_| super::files::layout::keep_damaged(path))
}

/// The pickups the file holds, those older than a week dropped.
///
/// # Errors
/// Not JSON of this shape.
pub fn read(text: &str, now_ms: u64) -> Result<PerDay, String> {
    let v: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let rules = v
        .get("rules")
        .and_then(serde_json::Value::as_object)
        .ok_or("it has no rules")?;
    let mut out = Vec::new();
    for (key, picks) in rules {
        let picks = picks
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let at = parse_utc(p.get("at")?.as_str()?)?;
                        let n = p.get("n").and_then(serde_json::Value::as_u64).unwrap_or(1);
                        Some(Pick {
                            at_ms: at,
                            units: u32::try_from(n.max(1))
                                .unwrap_or(MOST_UNITS)
                                .min(MOST_UNITS),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push((key.clone(), picks));
    }
    Ok(PerDay::of(out, now_ms))
}

/// The file's text.
#[must_use]
pub fn write(s: &PerDay) -> String {
    let mut rules = serde_json::Map::new();
    for (key, picks) in s.rules() {
        let list = picks
            .iter()
            .map(|p| serde_json::json!({ "at": format_utc(p.at_ms), "n": p.units }))
            .collect();
        rules.insert(key, serde_json::Value::Array(list));
    }
    serde_json::to_string(&serde_json::json!({ "version": 1, "rules": rules })).unwrap_or_default()
}

impl super::Native {
    /// `/ra loot today`: each Keep # per day rule of the profile in use with its pickups in its
    /// window, and any other rule with pickups on record; with `clear`, a rule's pickups or all.
    pub(crate) fn loot_today(&mut self, clear: Option<Option<String>>) -> String {
        use pyreal_automation::rynth_loot::per_day::DEFAULT_HOURS;
        let now = self.engine.wall().unix_ms;
        let rules = self.looting.per_day_rules();
        let Ok(mut s) = self.per_day.lock() else {
            return String::new();
        };
        match clear {
            Some(None) => {
                return if s.clear(None) {
                    "Keep # per day forgot every rule's pickups.".into()
                } else {
                    "Keep # per day has no pickups on record.".into()
                }
            }
            Some(Some(name)) => {
                return if s.clear(Some(&name)) {
                    format!(
                        "Keep # per day forgot the pickups of {name:?}, so it counts from 0 again."
                    )
                } else {
                    format!(
                        "Keep # per day has no pickups on record for {name:?}. /ra loot today lists them."
                    )
                }
            }
            None => {}
        }
        let mut lines = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        for (key, cap, hours) in rules {
            if shown.iter().any(|k| k.eq_ignore_ascii_case(&key)) {
                continue;
            }
            lines.push(format!("{key:?}: {}.", s.status(&key, hours, cap, now)));
            shown.push(key);
        }
        for (key, _) in s.rules() {
            if shown.iter().any(|k| k.eq_ignore_ascii_case(&key)) {
                continue;
            }
            let n = s.count(&key, DEFAULT_HOURS, now);
            lines.push(format!(
                "{key:?} is not a Keep # per day rule of this profile: {n} picked up in the last 24 h."
            ));
        }
        if lines.is_empty() {
            return "The loot profile in use has no Keep # per day rule, and no pickups are on \
                    record."
                .into();
        }
        lines.insert(0, "Keep # per day, counted for this character:".into());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::{load, read, write, FILE_NAME, MOST_UNITS};

    #[test]
    fn counts_that_do_not_read_are_kept_beside_the_file_written_over_them() {
        let dir = std::env::temp_dir().join(format!("pyreal-perday-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join(FILE_NAME);
        assert!(load(&path, 0).is_ok(), "none yet");
        let damaged = r#"{"version":1,"rules":{"Maps":[{"at":"#;
        std::fs::write(&path, damaged).expect("written");
        assert!(load(&path, 0).is_err());
        let kept = std::fs::read_to_string(dir.join(format!("{FILE_NAME}.damaged")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.unwrap_or_default(), damaged);
    }

    /// A pickup in the last frame before a logout.
    #[test]
    fn counts_not_yet_written_are_written_at_the_logout() {
        let dir = std::env::temp_dir().join(format!("pyreal-perday-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join(FILE_NAME);
        let mut n = crate::automation::Native::open(None, "Leafcull", "Alba");
        n.per_day_file = Some((path.clone(), 0));
        let now = n.engine.wall().unix_ms;
        n.per_day.lock().expect("the counts").record("Maps", 1, now);
        n.flush_learned();
        let kept = load(&path, now).map(|s| s.count("Maps", 24, now));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept, Ok(1));
    }

    #[test]
    fn rynthais_file_reads_and_writes_back_the_same() {
        let now = pyreal_automation::clock::parse_utc("2026-11-22T12:00:00Z").unwrap();
        let text = r#"{"version":1,"rules":{"Treasure Maps":[{"at":"2026-11-22T10:00:00Z","n":1},{"at":"2026-11-22T11:30:00.1234567Z","n":2}]}}"#;
        let s = read(text, now).expect("read");
        assert_eq!(s.count("treasure maps", 24, now), 3);
        let back = write(&s);
        assert!(back.contains(r#""at":"2026-11-22T10:00:00Z""#), "{back}");
        assert_eq!(read(&back, now).unwrap().count("Treasure Maps", 24, now), 3);
        assert!(read("[1]", now).is_err());
    }

    #[test]
    fn counts_saved_with_a_byte_order_mark_read() {
        let now = pyreal_automation::clock::parse_utc("2026-11-22T12:00:00Z").unwrap();
        let text = "\u{feff}{\"version\":1,\"rules\":{\"Maps\":[{\"at\":\"2026-11-22T10:00:00Z\",\"n\":2}]}}";
        let s = read(text, now).expect("read");
        assert_eq!(s.count("Maps", 24, now), 2);
    }

    /// Counts no pack could hold add up to a huge one, never round to a small one.
    #[test]
    fn huge_counts_in_the_file_stay_huge() {
        let now = pyreal_automation::clock::parse_utc("2026-11-22T12:00:00Z").unwrap();
        let pick = r#"{"at":"2026-11-22T10:00:00Z","n":4294967295}"#;
        let many = vec![pick; 5_000].join(",");
        let text = format!(r#"{{"version":1,"rules":{{"Maps":[{many}],"maps":[{pick}]}}}}"#);
        let mut s = read(&text, now).expect("read");
        s.record("Maps", 5, now);
        assert!(s.count("Maps", 24, now) >= MOST_UNITS);
        assert!(s.next_free("Maps", 24, 2, now).is_some());
    }
}
