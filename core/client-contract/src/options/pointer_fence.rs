//! Keep Pointer on Game Screen: whether the full-screen window keeps the pointer on its own
//! monitor. This client's own box, on by default, saved in the profile and read by the window
//! every frame.

use crate::view::PrefValue;

/// `[Display] KeepPointerOnScreen`: whether the full-screen window keeps the pointer inside it.
pub const KEEP_POINTER_ON_SCREEN: &str = crate::options::names::DISPLAY_KEEP_POINTER_ON_SCREEN;

/// The box's caption.
pub const CAPTION: &str = "Keep Pointer on Game Screen";

/// What the box does, for the row's tooltip.
pub const NOTE: &str =
    "Keeps the pointer on Pyreal's screen while it is full screen, so it never slips onto another \
     monitor. Switch to another program to use your other monitors.";

/// Whether the box is ticked until the player clears it.
pub const DEFAULT: bool = true;

/// Register the box in the option value store, at [`DEFAULT`].
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        KEEP_POINTER_ON_SCREEN,
        PrefValue::Bool(DEFAULT),
        super::store::DataType::Bool,
    ))
}

/// Whether the store says the full-screen window keeps the pointer. On until it says otherwise.
#[must_use]
pub fn keeps_pointer() -> bool {
    !matches!(
        super::store::inq_value(KEEP_POINTER_ON_SCREEN),
        Some(PrefValue::Bool(false))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::preferences::UserPreferences;

    /// On until cleared; cleared, the box is saved in the profile's `[Display]` section and read
    /// back.
    #[test]
    fn the_box_is_on_until_cleared_and_round_trips_through_the_profile() {
        use super::super::store;
        store::init();
        assert!(keeps_pointer());
        assert!(store::set_value(
            KEEP_POINTER_ON_SCREEN,
            PrefValue::Bool(false)
        ));
        assert!(!keeps_pointer());
        let text = store::save().to_text();
        assert!(text.contains("KeepPointerOnScreen=False\r\n"), "{text}");
        store::init();
        assert!(keeps_pointer());
        store::load(&UserPreferences::parse(&text).expect("the saved profile parses"));
        assert!(!keeps_pointer());
        store::clear();
    }
}
