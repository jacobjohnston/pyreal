//! The Import and Export buttons of Loot Sorting, Sense and the chat rules, and the Import of
//! RynthSuite's Profile file menu. Import asks the host
//! for the system's file picker and reads the file it picks; Export hands the host the text to
//! save where the player says. The formats are other tools' (`crate::interchange`).

use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;

/// The settings a button is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Sort,
    Sense,
    Chat,
    /// RynthSuite's settings profiles, in the Profile file menu.
    Profile,
}

/// What the host is asked to do with its file pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequest {
    /// Pick a file to read for `Subject`, with these extensions.
    Import(Subject, &'static [&'static str]),
    /// Save the text where the player says, the file name offered, and the line to show once
    /// it is saved.
    Export {
        subject: Subject,
        text: String,
        name: String,
        done: String,
    },
}

/// How long a result line stays, in seconds.
const NOTE_FOR: f64 = 8.0;

/// The requests waiting for the host, what it read back, and the last result.
#[derive(Debug, Default)]
pub struct Exchange {
    /// Taken by the host each frame.
    pub requests: Vec<FileRequest>,
    /// The text of the file the host read, or why it could not; taken by the feature.
    pub reply: Option<(Subject, Result<String, String>)>,
    /// The name of the file `reply` was read from.
    pub file: String,
    /// The line to show after a save, or why it failed; taken by the feature.
    pub saved: Option<(Subject, Result<String, String>)>,
    /// Whether the host has a file picker.
    pub can_browse: bool,
    /// The last result, for its feature, and when it came.
    note: Option<(Subject, String, f64)>,
}

/// Which button was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    None,
    Import,
    Export,
}

impl Exchange {
    /// The text read for `subject`, when the host has read a file for it.
    pub fn take_reply(&mut self, subject: Subject) -> Option<Result<String, String>> {
        if self.reply.as_ref().is_some_and(|(s, _)| *s == subject) {
            self.reply.take().map(|(_, r)| r)
        } else {
            None
        }
    }

    /// The result of a save for `subject`, shown from `now`.
    pub fn follow_save(&mut self, subject: Subject, now: f64) {
        if self.saved.as_ref().is_some_and(|(s, _)| *s == subject) {
            if let Some((_, r)) = self.saved.take() {
                self.tell(subject, r.unwrap_or_else(|why| why), now);
            }
        }
    }

    /// Show `line` for `subject` from `now`.
    pub fn tell(&mut self, subject: Subject, line: String, now: f64) {
        self.note = Some((subject, line, now));
    }

    /// The result line for `subject` while it shows.
    #[must_use]
    pub fn note(&self, subject: Subject, now: f64) -> Option<&str> {
        self.note
            .as_ref()
            .filter(|(s, _, at)| *s == subject && now - at < NOTE_FOR)
            .map(|(_, l, _)| l.as_str())
    }

    /// The Import and Export buttons, side by side in `r`.
    pub fn buttons(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) -> Click {
        let gap = 6.0 * p.scale;
        let w = (r.w - gap) / 2.0;
        let import = Rect::new(r.x, r.y, w, r.h);
        let export = Rect::new(r.x + w + gap, r.y, w, r.h);
        if kit::button(p, ctx, import, "Import", self.can_browse) {
            return Click::Import;
        }
        if kit::button(p, ctx, export, "Export", self.can_browse) {
            return Click::Export;
        }
        Click::None
    }
}

/// The line after an import: "Imported 12 rules." with what was left out.
#[must_use]
pub fn imported(n: usize, left_out: usize, noun: &str) -> String {
    said("Imported", n, left_out, noun)
}

/// The line after an export: "Exported 12 rules." with what was left out.
#[must_use]
pub fn exported(n: usize, left_out: usize, noun: &str) -> String {
    said("Exported", n, left_out, noun)
}

/// "Imported 1 rule.", "Exported 12 names. 2 left out."; `noun` is plural.
fn said(done: &str, n: usize, left_out: usize, noun: &str) -> String {
    let noun = if n == 1 {
        noun.strip_suffix('s').unwrap_or(noun)
    } else {
        noun
    };
    if left_out == 0 {
        format!("{done} {n} {noun}.")
    } else {
        format!("{done} {n} {noun}. {left_out} left out.")
    }
}
