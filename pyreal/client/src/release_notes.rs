//! The Release Notes window's text: the website's `patch-notes.json`
//! ([`pyreal_launch::patch_notes`]), read off the frame thread each time the window opens and
//! kept only while Pyreal runs. A read that fails leaves what was read before.

use std::sync::{mpsc, Arc};

use pyreal_horizon::front_door::{ReleaseNotesView, ReleaseRow};
use pyreal_launch::patch_notes::{self, VersionNotes};
use pyreal_launch::update::{is_offered, Release};

/// The website, its patch notes, and its page with the downloads.
pub const WEBSITE: &str = "https://pyrealclient.app";
const NOTES_URL: &str = "https://pyrealclient.app/patch-notes.json";
pub const DOWNLOAD_PAGE: &str = "https://pyrealclient.app/#download";

/// The notes as last read, for a build of one version.
#[derive(Debug)]
pub struct ReleaseNotes {
    current: String,
    releases: Arc<[ReleaseRow]>,
    /// The newest release, when it is newer than this build.
    newer: Option<String>,
    reading: Option<mpsc::Receiver<Result<Vec<VersionNotes>, String>>>,
    /// Whether the last read failed.
    failed: bool,
}

impl ReleaseNotes {
    /// None read yet, for a build of version `current`.
    #[must_use]
    pub fn new(current: &str) -> Self {
        Self {
            current: current.to_owned(),
            releases: Arc::from([]),
            newer: None,
            reading: None,
            failed: false,
        }
    }

    /// Read the notes again, unless a read is under way.
    pub fn read(&mut self) {
        self.read_using(crate::update_check::download);
    }

    /// [`Self::read`], with `fetch` reading the address on the reading thread.
    pub fn read_using(
        &mut self,
        fetch: impl FnOnce(&str, usize) -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        if self.reading.is_some() {
            return;
        }
        self.failed = false;
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("release-notes".into())
            .spawn(move || {
                let got = fetch(NOTES_URL, patch_notes::MAX_NOTES_BYTES)
                    .and_then(|bytes| patch_notes::parse(&bytes));
                let _ = tx.send(got);
            });
        match spawned {
            Ok(_) => self.reading = Some(rx),
            Err(e) => {
                tracing::info!("the release notes were not read: {e}");
                self.failed = true;
            }
        }
    }

    /// Take in a read that finished.
    pub fn poll(&mut self) {
        let Some(rx) = &self.reading else {
            return;
        };
        let got = match rx.try_recv() {
            Ok(got) => got,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("the read stopped".to_owned()),
        };
        self.reading = None;
        match got {
            Ok(versions) => self.keep(versions),
            Err(e) => {
                tracing::info!("the release notes were not read: {e}");
                self.failed = true;
            }
        }
    }

    fn keep(&mut self, versions: Vec<VersionNotes>) {
        self.newer = versions.first().and_then(|v| {
            let latest = Release {
                version: v.version.clone(),
                url: String::new(),
                prerelease: false,
            };
            is_offered(&latest, &self.current, false).then_some(latest.version)
        });
        self.releases = versions
            .into_iter()
            .map(|v| ReleaseRow {
                version: v.version,
                date: v.date,
                notes: v.notes,
            })
            .collect();
    }

    /// What the window shows.
    #[must_use]
    pub fn view(&self) -> ReleaseNotesView {
        ReleaseNotesView {
            releases: Arc::clone(&self.releases),
            newer: self.newer.clone(),
            failed: self.failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(versions: &[&str]) -> Vec<u8> {
        let rows: Vec<String> = versions
            .iter()
            .map(|v| format!(r#"{{"version":"{v}","date":"2026-12-24","notes":["In {v}"]}}"#))
            .collect();
        format!(r#"{{"schema":1,"versions":[{}]}}"#, rows.join(",")).into_bytes()
    }

    /// `notes` after a read that came to `got`.
    fn read(notes: &mut ReleaseNotes, got: Result<Vec<u8>, String>) -> ReleaseNotesView {
        notes.read_using(move |url, _| {
            assert!(url.starts_with("https://"), "{url}");
            got
        });
        while notes.reading.is_some() {
            notes.poll();
            std::thread::yield_now();
        }
        notes.view()
    }

    #[test]
    fn every_release_is_shown_and_only_the_newest_is_offered_when_it_is_newer() {
        let all = ["0.6.1", "0.6.0", "0.5.7"];
        for (current, newer) in [
            ("0.5.7", Some("0.6.1")),
            ("0.6.0", Some("0.6.1")),
            ("0.6.1-preview.1", Some("0.6.1")),
            ("0.6.1", None),
            ("0.7.0-preview.1", None),
        ] {
            let v = read(&mut ReleaseNotes::new(current), Ok(file(&all)));
            let shown: Vec<&str> = v.releases.iter().map(|r| r.version.as_str()).collect();
            assert_eq!(shown, all, "{current}");
            assert_eq!(v.newer.as_deref(), newer, "{current}");
            assert!(!v.failed);
        }
    }

    #[test]
    fn a_read_that_fails_says_so_and_keeps_what_was_read_before() {
        let mut notes = ReleaseNotes::new("0.5.7");
        let v = read(&mut notes, Err("offline".into()));
        assert!(v.failed && v.releases.is_empty() && v.newer.is_none());
        let v = read(&mut notes, Ok(file(&["0.6.0"])));
        assert!(!v.failed);
        let v = read(&mut notes, Ok(b"<html>".to_vec()));
        assert!(v.failed);
        assert_eq!(v.releases.len(), 1);
        assert_eq!(v.newer.as_deref(), Some("0.6.0"));
    }

    #[test]
    fn the_pages_opened_are_the_websites() {
        assert_eq!(WEBSITE, "https://pyrealclient.app");
        assert!(DOWNLOAD_PAGE.starts_with(WEBSITE) && NOTES_URL.starts_with(WEBSITE));
    }
}
