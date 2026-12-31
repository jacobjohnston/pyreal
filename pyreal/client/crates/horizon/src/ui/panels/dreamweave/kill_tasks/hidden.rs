//! The kill tasks a character keeps off the Activity card, in a file of its own in the settings
//! folder ([`file_name`]). One stays hidden while it is under way or ready to turn in, through
//! logins, and is forgotten once it is over, so that taking it again shows it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{Task, TaskState};

/// The tasks hidden, and their file.
#[derive(Debug, Clone, Default)]
pub struct Hidden {
    path: Option<PathBuf>,
    /// When each task hidden had last been turned in, by its id.
    tasks: BTreeMap<String, u32>,
}

impl Hidden {
    /// The tasks character `name` hides on the world at `address`, read from `dir`. With no
    /// folder what is hidden lasts until the next login.
    #[must_use]
    pub fn load(dir: Option<&Path>, address: &str, name: &str) -> Self {
        let path = dir.map(|d| d.join(file_name(address, name)));
        let tasks = path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        Self { path, tasks }
    }

    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.tasks.contains_key(id)
    }

    pub(super) fn hide(&mut self, t: &Task) {
        self.tasks.insert(t.id.clone(), t.turned_in_at);
        self.save();
    }

    pub(super) fn show(&mut self, id: &str) {
        if self.tasks.remove(id).is_some() {
            self.save();
        }
    }

    /// Forget `t` when the run it was hidden in is over.
    pub(super) fn follow(&mut self, t: &Task) {
        let under_way = matches!(t.state, TaskState::InProgress | TaskState::Ready);
        let kept = self.tasks.get(&t.id);
        if kept.is_some_and(|at| !under_way || t.turned_in_at > *at) {
            self.show(&t.id);
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(&self.tasks)));
        if let Err(e) = written {
            tracing::warn!("the hidden kill tasks were not kept: {e}");
        }
    }
}

/// The file a character's hidden kill tasks are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    crate::ui::panels::marks::file_name(address, name).replacen(
        "horizon-marks-",
        "horizon-dreamweave-hidden-tasks-",
        1,
    )
}

/// The file's text: a task a line, when it had last been turned in and its id.
fn to_text(tasks: &BTreeMap<String, u32>) -> String {
    tasks
        .iter()
        .map(|(id, at)| format!("{at} {id}\n"))
        .collect()
}

/// The tasks in a file's text; a line it cannot read is passed over.
fn parse(text: &str) -> BTreeMap<String, u32> {
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, id)| !id.is_empty())
        .filter_map(|(at, id)| Some((id.to_owned(), at.parse().ok()?)))
        .collect()
}
