//! RynthOracle, RynthSuite's quest helper: its lists, its rules and its files, with no drawing and
//! no game. The quest log over the server's `/myquests`, the trackers, augmentations, societies,
//! titles and cantrips, a guide read from the AC Community Wiki, and a search over it all.
//!
//! **Depends on** nothing else in the workspace. **Used by** `pyreal-horizon`, which draws its
//! windows and keeps a character's state, and `pyreal-client`, which makes its web requests.
//!
//! **Must never** draw, reach the network itself, or ask the server for anything: it takes chat
//! lines and answers from its caller.
//!
//! Its lists and most of its rules come from Oracle of Dereth: `docs/plugins/THIRD-PARTY.md`.

pub mod ai;
pub mod ask;
pub mod augs;
pub mod book;
pub mod cantrips;
pub mod catalog;
pub mod command;
mod csv;
pub mod feed;
pub mod files;
pub mod flags;
pub mod guide;
pub mod places;
pub mod progress;
pub mod rewards;
pub mod settings;
pub mod society;
pub mod time;
pub mod timer;
pub mod titles;
pub mod trackers;
pub mod void;
pub mod wiki;

#[cfg(test)]
mod tests;

/// Whether a text holds each of a search's words, in any case.
pub fn matches_all(text: &str, terms: &[String]) -> bool {
    let text = text.to_lowercase();
    terms.iter().all(|t| text.contains(t.as_str()))
}

/// A search box's words, in lower case.
pub fn terms(search: &str) -> Vec<String> {
    search.split_whitespace().map(str::to_lowercase).collect()
}
