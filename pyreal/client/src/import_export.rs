//! The Import and Export buttons' files: the system's pickers, run for the interface's requests,
//! with what was read or saved handed back.

use std::path::{Path, PathBuf};

use pyreal_horizon::interchange::MAX_TEXT;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, MetaRequest};
use pyreal_horizon::ui::panels::file_exchange::FileRequest;

/// One frame's part: every file the interface asked for, picked, read or saved.
pub fn step(app: &mut crate::app::App) {
    let Some(h) = app.shell_mut().horizon_mut() else {
        return;
    };
    // Add a Meta File on the Automation window's Metas tab.
    let auto = &mut h.ui.windows.automation;
    if std::mem::take(&mut auto.metas.pick) {
        if let Some(path) = pick_meta() {
            let folder = auto.view.metas.as_ref().and_then(|m| m.folder.clone());
            let taken = path
                .file_name()
                .zip(folder)
                .is_some_and(|(f, d)| d.join(f).exists());
            if taken {
                auto.metas.adding = Some(path);
            } else {
                auto.request(AutomationRequest::Meta(MetaRequest::Add(path, false)));
            }
        }
    }
    let ex = &mut h.ui.windows.exchange;
    ex.can_browse = cfg!(any(target_os = "macos", windows));
    for r in std::mem::take(&mut ex.requests) {
        match r {
            FileRequest::Import(subject, kinds) => {
                if let Some(path) = pick(kinds) {
                    ex.reply = Some((subject, read(&path)));
                }
            }
            FileRequest::Export {
                subject,
                text,
                name,
                done,
            } => {
                if let Some(path) = save_as(&name) {
                    let saved = std::fs::write(&path, text)
                        .map(|()| done)
                        .map_err(|e| format!("Could not save: {e}"));
                    ex.saved = Some((subject, saved));
                }
            }
        }
    }
}

/// The file's text, when it is small enough to be settings.
fn read(path: &Path) -> Result<String, String> {
    let too_big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_TEXT as u64);
    if too_big {
        return Err("That file is too large.".to_owned());
    }
    std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| format!("Could not read it: {e}"))
}

#[cfg(any(target_os = "macos", windows))]
fn pick(kinds: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Settings", kinds)
        .pick_file()
}

#[cfg(any(target_os = "macos", windows))]
fn pick_meta() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Metas", &["met", "af"])
        .pick_file()
}

/// No picker on this system.
#[cfg(not(any(target_os = "macos", windows)))]
fn pick_meta() -> Option<PathBuf> {
    None
}

#[cfg(any(target_os = "macos", windows))]
fn save_as(name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_file_name(name).save_file()
}

/// No picker on this system.
#[cfg(not(any(target_os = "macos", windows)))]
fn pick(_: &[&str]) -> Option<PathBuf> {
    None
}

/// No picker on this system.
#[cfg(not(any(target_os = "macos", windows)))]
fn save_as(_: &str) -> Option<PathBuf> {
    None
}
