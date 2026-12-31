//! What a sort would do now, before anything moves, planned on a planner of its own.

use super::packs::Packs;
use super::plan::{MoveKind, Options, Pass, PlanView, Planner, Scope, SortMove};
use super::rules::SortRule;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// Moves to another pack, in the order a sort would make them.
    pub moves: Vec<SortMove>,
    pub view: PlanView,
}

impl Preview {
    /// As Sort now would go, or Clean.
    #[must_use]
    pub fn new(
        packs: &Packs,
        rules: &[SortRule],
        options: Options<'_>,
        held: &dyn Fn(u32) -> bool,
        clean: bool,
    ) -> Self {
        let mut planner = Planner::default();
        let mut moves = planner.plan(Pass {
            packs,
            rules,
            scope: if clean { Scope::Clean } else { Scope::All },
            force: true,
            now: 0,
            settle_ms: 0,
            options,
            held,
        });
        moves.retain(|m| m.kind == MoveKind::Route);
        Self {
            moves,
            view: planner.view,
        }
    }
}
