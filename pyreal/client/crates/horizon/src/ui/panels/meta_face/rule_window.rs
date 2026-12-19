//! The Edit Meta Rule window, RynthCore's MetaFace.RuleWindow: the Meta panel's rule editor on its
//! own, in a window of its own. It is a second `MetaFace` that only ever shows the editor, with the
//! same State, Name, Conditions and Actions, the same saving and the same Delete rule. Back becomes
//! Close, and whenever the editor ends the window shuts. The Meta panel can be open beside it.

use super::{MetaFace, View};
use crate::ui::panels::automation::MetaRuleDto;

impl MetaFace {
    /// Opens the editor on rule `index`, or on a new rule when `None`, at the window's next frame.
    pub(crate) fn ask_window(&mut self, index: Option<usize>, rule: MetaRuleDto) {
        self.rule_asked = Some((index, rule));
    }

    /// The window's part of a frame, before anything is drawn: false when there is nothing to show
    /// (the window came back with the saved layout, or the editor ended).
    pub(super) fn rule_window_frame(&mut self) -> bool {
        if let Some((index, rule)) = self.rule_asked.take() {
            self.open_editor(index, rule);
        }
        self.view == View::Editor
    }
}
