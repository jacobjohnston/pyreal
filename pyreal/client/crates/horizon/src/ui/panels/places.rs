//! Where the player left each window in the game's window, kept for each character in a file of its
//! own beside the other interface files: whether it was open and where it stood. It is RynthCore's
//! Remember Open Windows and Positions, which Settings > Interface turns off.
//!
//! When the character comes into the world each window it kept a place for opens there, and each
//! one the player opens at any time that was left open opens again. A window popped out into one of
//! its own is the pop-outs' ([`super::popout::saved`]). RynthAi's dashboard keeps its own place, so only
//! whether it was open is kept here.
//!
//! The file holds one line for each window, `window name open|shut x y`, tabs between, its top-left
//! corner in screen pixels, and for a window the player sized `size name w h`, in layout units. A
//! line this build cannot read is written back as it was.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{popout, sizes, WindowId, Windows};

/// The least time between two writes of the file: a window dragged says its place every frame.
const REST: f64 = 1.0;

/// What is kept of one window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kept {
    /// It was open.
    pub open: bool,
    /// Where its top-left corner stood, in screen pixels.
    pub at: Option<(i32, i32)>,
}

/// One character's windows.
#[derive(Debug, Default)]
pub struct Places {
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// By the window's kept name ([`popout::kept_name`]).
    kept: BTreeMap<String, Kept>,
    /// The sizes the player gave, by the same names, in layout units.
    sizes: BTreeMap<String, (i32, i32)>,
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
    format!("horizon-windows-{}-{}.txt", safe(address), safe(name))
}

/// The line `window name open|shut [x y]`, tabs between; `None` for any other.
fn line(text: &str) -> Option<(&str, Kept)> {
    let mut f = text.split('\t');
    if f.next()? != "window" {
        return None;
    }
    let name = f.next().filter(|n| !n.is_empty())?;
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
    f.next().is_none().then_some((name, Kept { open, at }))
}

/// The line `size name w h`, tabs between; `None` for any other.
fn size_line(text: &str) -> Option<(&str, (i32, i32))> {
    let mut f = text.split('\t');
    if f.next()? != "size" {
        return None;
    }
    let name = f.next().filter(|n| !n.is_empty())?;
    let size: (i32, i32) = (
        f.next()?.trim().parse().ok()?,
        f.next()?.trim().parse().ok()?,
    );
    (f.next().is_none() && size.0 > 0 && size.1 > 0).then_some((name, size))
}

impl Places {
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
        self.sizes.clear();
        self.others.clear();
        self.changed = false;
        for l in text.lines() {
            match line(l) {
                Some((name, kept)) => {
                    self.kept.insert(name.to_owned(), kept);
                }
                None => match size_line(l) {
                    Some((name, size)) => {
                        self.sizes.insert(name.to_owned(), size);
                    }
                    None => self.others.push(l.to_owned()),
                },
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
            let open = if k.open { "open" } else { "shut" };
            text.push_str(&format!("window\t{name}\t{open}"));
            if let Some((x, y)) = k.at {
                text.push_str(&format!("\t{x}\t{y}"));
            }
            text.push('\n');
        }
        for (name, (w, h)) in &self.sizes {
            text.push_str(&format!("size\t{name}\t{w}\t{h}\n"));
        }
        text
    }

    /// Whether a character's file has been taken up.
    #[must_use]
    pub const fn loaded(&self) -> bool {
        self.loaded_for.is_some()
    }

    /// What is kept of the window named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Kept {
        self.kept.get(name).copied().unwrap_or_default()
    }

    /// Note how the window named `name` stands. A window never placed and never open stays out of
    /// the file.
    pub fn note(&mut self, name: &str, kept: Kept) {
        if !self.loaded() {
            return;
        }
        let was = self.kept.get(name).copied();
        if was == Some(kept) || (was.is_none() && kept == Kept::default()) {
            return;
        }
        self.kept.insert(name.to_owned(), kept);
        self.changed = true;
    }

    /// The size kept of the window named `name`, if the player gave it one.
    #[must_use]
    pub fn size(&self, name: &str) -> Option<(i32, i32)> {
        self.sizes.get(name).copied()
    }

    /// Note the size the player gave the window named `name`; `None` for the window's own.
    pub fn note_size(&mut self, name: &str, size: Option<(i32, i32)>) {
        if !self.loaded() || self.size(name) == size {
            return;
        }
        match size {
            Some(size) => self.sizes.insert(name.to_owned(), size),
            None => self.sizes.remove(name),
        };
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
            tracing::warn!("the windows' places were not kept: {e}");
        }
    }
}

/// Whether window `id`'s place is kept here: the dashboard keeps its own, its drawers aside.
fn keeps_place(id: WindowId) -> bool {
    id != WindowId::RynthAi
}

/// A place on the screen as the file keeps it.
fn whole((x, y): (f32, f32)) -> (i32, i32) {
    use pyreal_primitives::num::to_i32;
    (to_i32(x.round()), to_i32(y.round()))
}

impl Windows {
    /// Keep where the windows of the character `name` on the server at `address` stand and which
    /// are open, under `dir`. When the character is new here its windows are put where it left
    /// them, and the ones it left open that the player opens at any time are opened again; then
    /// they are noted as they stand at `now`.
    pub fn follow_places(&mut self, dir: Option<&Path>, address: &str, name: &str, now: f64) {
        if name.is_empty() {
            return;
        }
        if self.places.load_for(dir, address, name) {
            for id in WindowId::ALL {
                let Some(key) = popout::kept_name(id) else {
                    continue;
                };
                let kept = self.places.get(key);
                // A character with nothing kept takes the windows as they stand.
                let size = self.places.size(key);
                if sizes::least(id).is_some() && (kept != Kept::default() || size.is_some()) {
                    self.sizes.restore(id, size);
                }
                if let Some((x, y)) = kept.at.filter(|_| keeps_place(id)) {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a place on the screen.
                    let at = (x as f32, y as f32);
                    let s = self.states.entry(id).or_default();
                    s.pos = Some(at);
                    s.grab = None;
                }
                if kept.open
                    && popout::reopens(id)
                    && !self.popped.contains(&id)
                    && !self.pending.contains(&id)
                {
                    self.pending.push(id);
                }
            }
            return;
        }
        for id in WindowId::ALL {
            let Some(key) = popout::kept_name(id) else {
                continue;
            };
            // Still waiting to be opened: what is kept of it stands.
            if self.pending.contains(&id) {
                continue;
            }
            let s = self.states.get(&id);
            let kept = Kept {
                open: s.is_some_and(|s| s.open),
                at: s.and_then(|s| s.pos).filter(|_| keeps_place(id)).map(whole),
            };
            self.places.note(key, kept);
            if sizes::least(id).is_some() {
                self.places.note_size(key, self.sizes.kept(id));
            }
        }
        self.places.write(now);
    }

    /// Write what is kept of the windows' places, as the world or the interface is let go of.
    pub fn keep_places_now(&mut self) {
        self.places.write_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(text: &str) -> Places {
        let mut s = Places {
            loaded_for: Some("a|b".to_owned()),
            ..Places::default()
        };
        s.read(text);
        s
    }

    #[test]
    fn a_size_line_reads_its_width_and_height_and_is_written_as_it_was_read() {
        let text = "window\tmap\topen\t12\t30\nsize\tmap\t800\t400\n";
        let s = loaded(text);
        assert_eq!(s.size("map"), Some((800, 400)));
        assert_eq!(s.size("journal"), None);
        assert!(s.text().contains("size\tmap\t800\t400\n"));
        for bad in [
            "size\tmap\t0\t400",
            "size\tmap\t800",
            "size\t\t8\t9",
            "size\tmap\t1\t2\t3",
        ] {
            assert_eq!(size_line(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_window_line_reads_its_open_state_and_place() {
        let s = loaded("window\tsettings\topen\t120\t-4\nwindow\tmap\tshut\n");
        assert_eq!(
            s.get("settings"),
            Kept {
                open: true,
                at: Some((120, -4))
            }
        );
        assert_eq!(
            s.get("map"),
            Kept {
                open: false,
                at: None
            }
        );
        assert_eq!(s.get("inventory"), Kept::default());
    }

    #[test]
    fn lines_this_build_cannot_read_are_written_back_as_they_were() {
        for bad in [
            "",
            "garbage",
            "window",
            "window\t\topen",
            "window\tmap\tajar",
            "window\tmap\topen\t1",
            "window\tmap\topen\tx\t2",
            "window\tmap\topen\t1\t2\t3",
        ] {
            assert!(line(bad).is_none(), "{bad:?}");
        }
        let s = loaded("# a note\nwindow\tmap\topen\t1\t2\n");
        assert_eq!(s.text(), "# a note\nwindow\tmap\topen\t1\t2\n");
    }

    #[test]
    fn a_window_never_placed_or_opened_stays_out_of_the_file() {
        let mut s = loaded("");
        s.note("map", Kept::default());
        assert!(!s.changed);
        assert_eq!(s.text(), "");
        s.note(
            "map",
            Kept {
                open: true,
                at: Some((5, 6)),
            },
        );
        assert!(s.changed);
        // Once named, a shut window keeps its line.
        s.note("map", Kept::default());
        assert_eq!(s.text(), "window\tmap\tshut\n");
    }

    #[test]
    fn nothing_is_noted_before_a_character_is_taken_up() {
        let mut s = Places::default();
        s.note(
            "map",
            Kept {
                open: true,
                at: None,
            },
        );
        assert!(!s.changed);
    }

    #[test]
    fn each_character_and_server_has_a_file_of_its_own() {
        assert_eq!(
            file_name("127.0.0.1:9000", "+Aurelia Vale"),
            "horizon-windows-127_0_0_1_9000-_Aurelia_Vale.txt"
        );
        assert_ne!(file_name("a", "Cora"), file_name("b", "Cora"));
    }
}
