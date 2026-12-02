//! Players' files: the settings other tools wrote, brought into the engine's own settings, and
//! the engine's settings written back out.
//!
//! - [`layout`]: where the engine keeps its settings, and the move of earlier versions' files.
//! - [`usd`]: VTank settings profiles (`.usd`), read and written.
//! - [`rynth`]: RynthAi's settings and monster files (`.json`).
//! - [`utl`] and [`nav`]: loot profiles and routes, written back as other tools read them.
//! - [`metaf`]: metas as Metaf text (`.af`), read into the form a `.met` reads into.
//! - [`seed`]: RynthSuite's damage seed, read into learned weakness rows.
//! - [`bundle`]: what a file brings, in the engine's terms; [`import`] turns it into a report and
//!   applies it as one undo step; [`export`] writes a character's settings for another tool or
//!   another player; [`desk`] is the windows' side in the host.
//!
//! A file is data: reading one sets settings and lists, never runs code, and never switches a
//! feature on.

pub mod bundle;
pub mod desk;
pub mod export;
pub mod import;
pub mod layout;
pub mod metaf;
pub mod nav;
pub mod rynth;
pub mod seed;
pub mod usd;
pub mod utl;

#[cfg(test)]
mod tests;
