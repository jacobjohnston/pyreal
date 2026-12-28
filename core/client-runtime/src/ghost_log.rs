//! The ghost log, `ghosts.log` in the settings folder: a line for each monster the object stream
//! takes out as one the server no longer holds. Other players gone, however they went, are told to
//! the client's own log, which a bug report carries.

use crate::app::App;
use crate::platform::files;
use crate::shell::Shell;

/// Past this many bytes the older half is dropped.
const LIMIT: usize = 256 * 1024;

impl<S: Shell> App<S> {
    /// Add the monsters taken out this frame to the log.
    pub(crate) fn write_ghost_log(&mut self) {
        for line in self.objects.take_player_lines() {
            tracing::info!("player gone: {line}");
        }
        let lines = self.objects.take_ghost_lines();
        if lines.is_empty() {
            return;
        }
        let Some(dir) = self
            .cfg
            .preferences_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
        else {
            return;
        };
        let path = dir.join("ghosts.log");
        let mut text = files::read_to_string(&path).unwrap_or_default();
        if text.len() > LIMIT {
            let from = text
                .bytes()
                .enumerate()
                .skip(text.len() / 2)
                .find(|&(_, b)| b == b'\n')
                .map_or(text.len(), |(i, _)| i + 1);
            text.drain(..from);
        }
        let wall = crate::platform::clock::system_unix_time().map_or(0, |d| d.as_secs());
        for line in lines {
            text.push_str(&format!("{wall} {line}\n"));
        }
        let written = files::make_dirs(dir).and_then(|()| files::write(&path, text));
        if let Err(error) = written {
            tracing::warn!(%error, "the ghost log could not be saved");
        }
    }
}
