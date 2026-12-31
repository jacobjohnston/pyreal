//! RynthSort: RynthSuite's pack sorter. Rules, by kind of item or part of a name, send items to
//! side packs; every pack is kept tidy (stacks joined, items in order), and a sort can be put back.
//!
//! [`Sorter`] is the loop, one step a tick: one move at a time, each waited on until the server
//! answers. It works on a [`SortWorld`] the host gives it, and nothing here touches the game.
//! [`Desk`] is the sorter with its window and `/rsort`: what the host keeps for a character.
//! [`plan`] decides the moves, [`gate`] when none may go, [`touch`] which items the player is
//! using, [`jobs`] the packs another feature fills, [`edits`] the window's rule changes, and
//! [`screen`] what the window shows.
//!
//! It runs beside the run controller, whether or not the macro runs: Auto-sort starts off.

pub mod command;
pub mod controller;
pub mod data;
pub mod desk;
pub mod edits;
pub mod fix;
pub mod gate;
pub mod handy;
pub mod jobs;
pub mod kinds;
pub mod layouts;
pub mod moves;
pub mod order;
pub mod packs;
pub mod plan;
pub mod preview;
pub mod rules;
pub mod screen;
pub mod selected;
#[cfg(test)]
mod tests;
pub mod touch;

pub use command::{SortCommand, Verb};
pub use controller::{Event, FeedLine, SortWorld, Sorter};
pub use data::{SortData, SortSettings};
pub use desk::{Desk, Reply};
pub use gate::{Bot, Gate, GateInputs, LootWatch};
pub use jobs::{JobAnswer, JobAnswers, JobKind, PackJob};
pub use moves::{Observed, Refusal};
pub use packs::{Packs, SortItem, SortPack, SortSlot};
pub use plan::{MoveKind, Scope, SortMove};
pub use rules::SortRule;
pub use screen::{Screen, ScreenAsk, ScreenInputs};
pub use selected::Selected;
pub use touch::TouchWatch;
