//! What the frame loop's steps hold, in parts: the interface's, the plugins' and RynthSuite's
//! processor time in a frame, for `@perfcapture` and the hitch reports.
//!
//! The parts are timed always, two clock readings each, on the thread the frame loop runs on.

use std::cell::Cell;
use std::time::Instant;

/// A part of a frame's processor time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The plugins' and the scripts' own code, in the `asset_cache` step.
    Plugins,
    /// RynthSuite's features deciding and acting, in the `asset_cache` step.
    RynthSuite,
    /// What RynthSuite and the plugins show, handed to the interface, in the `ui` step.
    PluginWindows,
    /// The game's state gathered for the interface, in the `ui` step.
    UiState,
    /// The interface's windows, bars and chat laid out, in the `ui` step.
    UiLayout,
    /// What the player did in the interface carried out, in the `ui` step.
    UiActions,
    /// The interface made ready to draw, before `prepare_device`.
    UiCompose,
    /// The interface drawn, in the `present_frame` step.
    UiDraw,
}

/// How many parts there are.
pub const PARTS: usize = 8;

/// The columns of the parts, in the enum's order.
pub const PART_COLUMNS: [&str; PARTS] = [
    "plugins",
    "rynthsuite",
    "plugin_windows",
    "ui_state",
    "ui_layout",
    "ui_actions",
    "ui_compose",
    "ui_draw",
];

thread_local! {
    static SPENT: Cell<[f32; PARTS]> = const { Cell::new([0.0; PARTS]) };
}

/// Runs `work`, adding its time to `part`.
pub fn time<R>(part: Part, work: impl FnOnce() -> R) -> R {
    let began = Instant::now();
    let done = work();
    add(part, began);
    done
}

/// Adds the time since `began` to `part`.
pub fn add(part: Part, began: Instant) {
    let mut spent = SPENT.get();
    spent[part as usize] += began.elapsed().as_secs_f32();
    SPENT.set(spent);
}

/// The seconds in each part since the last call.
#[must_use]
pub fn take() -> [f32; PARTS] {
    SPENT.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_timed_twice_in_a_frame_adds_up_and_the_next_frame_starts_from_nothing() {
        let _ = take();
        let rest = std::time::Duration::from_millis(2);
        time(Part::RynthSuite, || std::thread::sleep(rest));
        time(Part::RynthSuite, || std::thread::sleep(rest));
        let spent = take();
        assert!(spent[Part::RynthSuite as usize] >= 0.004, "{spent:?}");
        assert_eq!(spent.iter().filter(|s| **s > 0.0).count(), 1, "{spent:?}");
        assert_eq!(take(), [0.0; PARTS]);
        assert_eq!(PART_COLUMNS[Part::UiDraw as usize], "ui_draw");
    }
}
