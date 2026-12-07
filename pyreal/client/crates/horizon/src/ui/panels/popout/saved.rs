//! Where the player left each panel that pops out, kept for each character in a file of its own
//! beside the other interface files: whether it opens in a window of its own, whether it was open,
//! and where that window stood. With nothing kept, or nothing that can be read, every panel is
//! docked.
//!
//! The file is read and written only where panels can be popped out
//! ([`super::Windows::follow_popouts`]), so a system with no popped-out windows leaves another's
//! file as it found it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The least time between two writes of the file: a window dragged says its place every frame.
const REST: f64 = 1.0;

/// What is kept of one panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kept {
    /// It opens in a window of its own.
    pub out: bool,
    /// It was open.
    pub open: bool,
    /// Where its window stood, in the window host's units.
    pub at: Option<(i32, i32)>,
}

/// One character's popped-out panels.
#[derive(Debug, Default)]
pub struct Saved {
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// By the panel's kept name.
    kept: BTreeMap<String, Kept>,
    /// Lines this build cannot read, written back as they were.
    others: Vec<String>,
    /// Changed since it was last written.
    changed: bool,
    written_at: f64,
}

/// The file of the character `name` on the server at `address`.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-popouts-{}-{}.txt", safe(address), safe(name))
}

/// The line `window name out|docked open|shut [x y]`, tabs between; `None` for any other.
fn line(text: &str) -> Option<(&str, Kept)> {
    let mut f = text.split('\t');
    if f.next()? != "window" {
        return None;
    }
    let name = f.next().filter(|n| !n.is_empty())?;
    let out = match f.next()? {
        "out" => true,
        "docked" => false,
        _ => return None,
    };
    let open = match f.next()?.trim_end() {
        "open" => true,
        "shut" => false,
        _ => return None,
    };
    let at = match (f.next(), f.next()) {
        (None, _) => None,
        (Some(x), Some(y)) => Some((x.trim().parse().ok()?, y.trim().parse().ok()?)),
        (Some(_), None) => return None,
    };
    f.next().is_none().then_some((name, Kept { out, open, at }))
}

impl Saved {
    /// Take up the character's file under `dir`, writing out the last character's first. Whether
    /// this is another character than before.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) -> bool {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return false;
        }
        self.write_now();
        self.path = dir.map(|d| d.join(file_name(address, name)));
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
        self.read(text.as_deref().unwrap_or_default());
        self.loaded_for = Some(key);
        true
    }

    fn read(&mut self, text: &str) {
        self.kept.clear();
        self.others.clear();
        self.changed = false;
        for l in text.lines() {
            match line(l) {
                Some((name, kept)) => {
                    self.kept.insert(name.to_owned(), kept);
                }
                None => self.others.push(l.to_owned()),
            }
        }
    }

    /// The file's text.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        for l in &self.others {
            text.push_str(l);
            text.push('\n');
        }
        for (name, k) in &self.kept {
            let out = if k.out { "out" } else { "docked" };
            let open = if k.open { "open" } else { "shut" };
            text.push_str(&format!("window\t{name}\t{out}\t{open}"));
            if let Some((x, y)) = k.at {
                text.push_str(&format!("\t{x}\t{y}"));
            }
            text.push('\n');
        }
        text
    }

    /// Whether a character's file has been taken up.
    #[must_use]
    pub const fn loaded(&self) -> bool {
        self.loaded_for.is_some()
    }

    /// What is kept of the panel named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Kept {
        self.kept.get(name).copied().unwrap_or_default()
    }

    /// Note how the panel named `name` stands. A docked panel the file never named stays out of
    /// it, so a player who pops nothing out gets no file.
    pub fn note(&mut self, name: &str, kept: Kept) {
        if !self.loaded() {
            return;
        }
        let was = self.kept.get(name).copied();
        if was == Some(kept) || (was.is_none() && !kept.out) {
            return;
        }
        self.kept.insert(name.to_owned(), kept);
        self.changed = true;
    }

    /// Write what changed, at `now`, once the last write has had its rest.
    pub fn write(&mut self, now: f64) {
        if self.changed && (now - self.written_at >= REST || now < self.written_at) {
            self.written_at = now;
            self.write_now();
        }
    }

    /// Write what changed.
    pub fn write_now(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, self.text()));
        if let Err(e) = written {
            tracing::warn!("the popped-out windows' places were not kept: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(text: &str) -> Saved {
        let mut s = Saved {
            loaded_for: Some("a|b".to_owned()),
            ..Saved::default()
        };
        s.read(text);
        s
    }

    #[test]
    fn nothing_kept_and_nothing_readable_leave_every_panel_docked() {
        for text in [
            "",
            "\u{0}\u{1}garbage",
            "window",
            "window\tclients",
            "window\tclients\tout",
            "window\tclients\tsideways\topen",
            "window\tclients\tout\topen\t12",
            "window\tclients\tout\topen\ttwelve\t4",
            "window\tclients\tout\topen\t1\t2\t3",
            "window\t\tout\topen",
        ] {
            assert_eq!(loaded(text).get("clients"), Kept::default(), "{text:?}");
        }
    }

    #[test]
    fn a_kept_panel_reads_back_as_written_and_other_lines_stay() {
        let mut s = loaded("later\tthing\nwindow\tsomething-new\tout\tshut\r\n");
        let kept = Kept {
            out: true,
            open: true,
            at: Some((-1900, 40)),
        };
        s.note("clients", kept);
        let again = loaded(&s.text());
        assert_eq!(again.get("clients"), kept);
        assert!(again.get("something-new").out, "a panel this build lacks");
        assert!(again.text().starts_with("later\tthing\n"));
    }

    #[test]
    fn a_player_who_pops_nothing_out_changes_nothing() {
        let mut s = loaded("");
        s.note(
            "clients",
            Kept {
                open: true,
                ..Kept::default()
            },
        );
        assert!(!s.changed && s.text().is_empty());
        // Nothing is noted before a character's file is taken up.
        let mut s = Saved::default();
        s.note(
            "clients",
            Kept {
                out: true,
                ..Kept::default()
            },
        );
        assert!(!s.changed);
    }
}
