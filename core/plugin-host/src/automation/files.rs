//! Players' files: the settings other tools wrote, brought into the engine's own settings.
//!
//! - [`layout`]: where the engine keeps its settings, and the move of earlier versions' files.
//! - [`suite`]: where the suite folder is, and the copy into it of the earlier `automation/` folder.
//! - [`usd`]: VTank settings profiles (`.usd`), read and written.
//! - [`rynth`]: RynthAi's settings and monster files (`.json`).
//! - [`utl`] and [`nav`]: loot profiles and routes, written back as other tools read them.
//! - [`navs`]: the routes folder as RynthAi's nav picker lists it, and routes left elsewhere.
//! - [`metaf`]: metas as Metaf text (`.af`), read into the form a `.met` reads into.
//! - [`seed`]: RynthSuite's damage seed, read into learned weakness rows.
//! - [`hazards`]: RynthAi's lava and acid floor pictures and each dungeon's hazard cells.
//! - [`bundle`]: what a file brings, in the engine's terms; [`import`] turns it into a report and
//!   applies it as one undo step.
//! - [`listing`]: the windows' lists of files, looked at again once a second.
//! - [`named`]: the RynthAi panel's Loaded files: named settings profiles and layouts, and the
//!   file menu's Save As, New, Rename and Move to Deleted for them and for routes, loot profiles
//!   and metas.
//!
//! - [`profile`]: the Profile file menu's Import, a RynthAi or VTank profile made into a named one.
//!
//! A file is data: reading one sets settings and lists and never runs code. What an import has
//! switched on waits for the player to start the macro.

pub mod bundle;
pub mod hazards;
pub mod import;
pub mod layout;
pub mod listing;
pub mod metaf;
pub mod named;
pub mod nav;
pub mod navs;
pub mod profile;
pub mod rynth;
pub mod seed;
pub mod suite;
pub mod usd;
pub mod utl;

/// Whether `name`, from a file somebody else may have written, stays in the folder it is joined
/// to: no drive, no network share, no path from the root and no `..`, however the system reads
/// its separators.
#[must_use]
pub fn stays_inside(name: &str) -> bool {
    !name.starts_with(['/', '\\'])
        && !name.contains(':')
        && !name.split(['/', '\\']).any(|part| part.trim() == "..")
}

#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod named_tests;
#[cfg(test)]
mod suite_tests;
#[cfg(test)]
mod tests;
