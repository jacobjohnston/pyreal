//! What each public release changed, in short lines for players: the website's `patch-notes.json`
//! ([`parse`]). The client reads the file off the frame thread; nothing here touches the network.

use pyreal_plugin_api::manifest::PluginVersion;
use serde::Deserialize;

/// The most of a `patch-notes.json` that is read.
pub const MAX_NOTES_BYTES: usize = 1024 * 1024;

/// The form of the file read here.
const SCHEMA: u64 = 1;
/// The most releases, the most notes of one and the most characters of a note kept.
const MAX_VERSIONS: usize = 500;
const MAX_NOTES: usize = 100;
const MAX_NOTE_CHARS: usize = 500;

/// A release and what it changed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VersionNotes {
    pub version: String,
    /// The day it came out, `2026-12-24`.
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Deserialize)]
struct Head {
    schema: u64,
}

#[derive(Deserialize)]
struct File {
    versions: Vec<VersionNotes>,
}

/// The releases a `patch-notes.json` names, newest first: those with a SemVer version and notes.
///
/// # Errors
/// Text of another form, or with no release in it.
pub fn parse(bytes: &[u8]) -> Result<Vec<VersionNotes>, String> {
    let wrong = |e: serde_json::Error| format!("not patch notes: {e}");
    let head: Head = serde_json::from_slice(bytes).map_err(wrong)?;
    if head.schema != SCHEMA {
        return Err(format!("patch notes of schema {}", head.schema));
    }
    let file: File = serde_json::from_slice(bytes).map_err(wrong)?;
    let mut versions: Vec<(PluginVersion, VersionNotes)> = file
        .versions
        .into_iter()
        .take(MAX_VERSIONS)
        .filter_map(|v| {
            let notes: Vec<String> = v
                .notes
                .iter()
                .map(|n| line(n))
                .filter(|n| !n.is_empty())
                .take(MAX_NOTES)
                .collect();
            let version = PluginVersion::parse(&v.version)?;
            (!notes.is_empty()).then_some((version, VersionNotes { notes, ..v }))
        })
        .collect();
    versions.sort_by(|(a, _), (b, _)| b.precedence(a));
    if versions.is_empty() {
        return Err("patch notes of no release".to_owned());
    }
    Ok(versions.into_iter().map(|(_, v)| v).collect())
}

/// `note` as one line of printable text.
fn line(note: &str) -> String {
    let flat: String = note
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NOTE_CHARS)
        .collect();
    flat.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_releases_come_newest_first_with_their_notes_and_keys_not_known_are_passed_over() {
        let got = parse(
            br#"{"schema":1,"made":"today","versions":[
                {"version":"0.5.9","date":"2026-12-20","notes":["Older"]},
                {"version":"0.5.10","date":"2026-12-24","notes":["One","Two\n words "],"mood":"good"}]}"#,
        )
        .unwrap();
        assert_eq!(
            got.iter().map(|v| v.version.as_str()).collect::<Vec<_>>(),
            ["0.5.10", "0.5.9"]
        );
        assert_eq!(got[0].date, "2026-12-24");
        assert_eq!(got[0].notes, ["One", "Two words"]);
    }

    #[test]
    fn a_release_with_no_notes_or_no_version_is_left_out() {
        let got = parse(
            br#"{"schema":1,"versions":[{"version":"0.6.0","notes":[" "]},{"version":"soon","notes":["A"]},
                {"version":"0.5.7","notes":["B"]}]}"#,
        )
        .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].version, "0.5.7");
    }

    #[test]
    fn another_schema_or_another_file_is_refused() {
        for text in [
            r#"{"schema":2,"versions":[{"version":"0.5.7","notes":["A"]}]}"#,
            r#"{"schema":2,"releases":{}}"#,
            r#"{"schema":1,"versions":[]}"#,
            "<html>",
            "",
        ] {
            assert!(parse(text.as_bytes()).is_err(), "{text}");
        }
    }
}
