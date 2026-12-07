//! The meta as the RynthAi panel shows it: the metas folder, the one chosen, its switch and its
//! states. The run controller fills [`MetasView`]; each control goes back as an
//! [`super::AutomationRequest::Meta`].

use std::path::PathBuf;

/// One state of the meta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaState {
    pub name: String,
    pub now: bool,
}

/// What the run controller says of the meta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetasView {
    /// The folder's metas: file name, name and how many states.
    pub files: Vec<(String, String, usize)>,
    pub chosen: Option<String>,
    pub on: bool,
    pub states: Vec<MetaState>,
    /// The metas folder.
    pub folder: Option<PathBuf>,
}

/// What the player asked of the meta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaRequest {
    /// Choose the meta in this file of the folder.
    Choose(String),
    Switch(bool),
    Reload,
    OpenFolder,
}
