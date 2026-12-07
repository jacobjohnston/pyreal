//! The performance panel: frame rate and frame time over the game, whatever the interface.
//!
//! This is this client's own option, not a retail one, and it belongs to no interface:
//! [`PERFORMANCE_PANEL`] is a boolean in the option value store ([`crate::options::store::init`]),
//! saved in the profile like any other, and the
//! [`crate::actions::pyreal::TOGGLE_PERFORMANCE_PANEL`] action flips it. [`DETAILED`] adds the
//! frame's parts, the render scale and where the video memory goes.

use crate::view::PrefValue;

/// `[Debug] PerformancePanel`: whether the performance panel shows.
pub const PERFORMANCE_PANEL: &str = crate::options::names::PERFORMANCE_PANEL;

/// `[Debug] PerformancePanelDetailed`: whether the panel shows every line, not only the frame
/// rate, the frame times, the video memory and the build.
pub const DETAILED: &str = crate::options::names::PERFORMANCE_PANEL_DETAILED;

/// The options' captions, literal text: no string table has one.
pub const CAPTION: &str = "Performance Panel";
pub const DETAILED_CAPTION: &str = "Detailed Performance Panel";

/// Register both options in the option value store, off.
pub fn register() -> usize {
    [PERFORMANCE_PANEL, DETAILED]
        .into_iter()
        .map(|name| {
            usize::from(super::store::register_preference(
                name,
                PrefValue::Bool(false),
                super::store::DataType::Bool,
            ))
        })
        .sum()
}

/// Whether the store says the panel shows.
#[must_use]
pub fn shown() -> bool {
    matches!(
        super::store::inq_value(PERFORMANCE_PANEL),
        Some(PrefValue::Bool(true))
    )
}

/// Whether the store says the panel shows every line.
#[must_use]
pub fn detailed() -> bool {
    matches!(
        super::store::inq_value(DETAILED),
        Some(PrefValue::Bool(true))
    )
}

/// Flip the option in the store, and return the value it now holds.
pub fn toggle() -> PrefValue {
    let v = PrefValue::Bool(!shown());
    let _ = super::store::set_value(PERFORMANCE_PANEL, v.clone());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_is_off_until_toggled_and_toggles_back() {
        super::super::store::init();
        assert!(!shown());
        assert_eq!(toggle(), PrefValue::Bool(true));
        assert!(shown());
        assert_eq!(toggle(), PrefValue::Bool(false));
        assert!(!shown());
    }

    #[test]
    fn the_detailed_panel_is_off_until_set_and_kept_in_the_profile() {
        super::super::store::init();
        assert!(!shown() && !detailed(), "both start off");
        let defaults = super::super::sheet::defaults(super::super::sheet::PageId::Client);
        for name in [PERFORMANCE_PANEL, DETAILED] {
            assert!(
                defaults.contains(&(name, super::super::config::PrefValueConst::Bool(false))),
                "the Defaults button turns {name} off"
            );
        }
        let ini = crate::persist::preferences::UserPreferences::parse(
            "[Debug]\r\nPerformancePanel=True\r\nPerformancePanelDetailed=True\r\n",
        )
        .expect("the ini parses");
        assert_eq!(super::super::store::load(&ini), (2, 0));
        assert!(shown() && detailed());
        assert_eq!(
            super::super::sheet::topic_of_preference(DETAILED),
            Some(super::super::sheet::Topic::Interface)
        );
    }

    /// A profile saved while the box was on the Graphics tab still shows the panel.
    #[test]
    fn a_profile_from_before_the_move_keeps_the_panel_shown() {
        super::super::store::init();
        let ini = crate::persist::preferences::UserPreferences::parse(
            "[Debug]\r\nPerformancePanel=True\r\n",
        )
        .expect("the ini parses");
        assert_eq!(super::super::store::load(&ini), (1, 0));
        assert!(shown());
        assert_eq!(
            super::super::sheet::topic_of_preference(PERFORMANCE_PANEL),
            Some(super::super::sheet::Topic::Interface)
        );
    }
}
