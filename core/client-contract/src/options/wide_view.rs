//! Wider View on Ultrawide Screens: whether a screen wider than 16:9 keeps the height of the view
//! a 16:9 one has, so it shows more to the sides. This client's own box, off by default, which
//! leaves the client's own rule ([`crate::camera::fov_y_from_preference`]) as it is.

use crate::view::PrefValue;

/// `[Render] WideScreenView`: whether an ultrawide screen shows more to the sides.
pub const WIDE_SCREEN_VIEW: &str = crate::options::names::WIDE_SCREEN_VIEW;

/// The box's caption.
pub const CAPTION: &str = "Wider View on Ultrawide Screens";

/// What the box does, for the row's tooltip.
pub const NOTE: &str = "On a screen wider than 16:9, show more to the sides and keep the view as \
     tall as on a 16:9 screen. Things near the sides look stretched when the field of view is wide.";

/// Whether the box starts ticked.
pub const DEFAULT: bool = false;

/// The widest aspect the field of view narrows for while the box is ticked.
pub const WIDEST_ASPECT: f32 = 16.0 / 9.0;

/// Register the box in the option value store, at [`DEFAULT`].
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        WIDE_SCREEN_VIEW,
        PrefValue::Bool(DEFAULT),
        super::store::DataType::Bool,
    ))
}

/// The aspect the field of view is worked out for on a view of `aspect`, the box `ticked` or not.
#[must_use]
pub fn fov_aspect(aspect: f32, ticked: bool) -> f32 {
    if ticked {
        aspect.min(WIDEST_ASPECT)
    } else {
        aspect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{fov_y_from_preference, DEG_TO_RAD};
    use crate::persist::preferences::UserPreferences;

    /// Ticked, 21:9 and 32:9 have the view height of 16:9 at each setting; 16:9 and narrower
    /// screens, and all screens with the box clear, have the client's own.
    #[test]
    fn an_ultrawide_screen_keeps_the_height_of_a_16_9_one() {
        let fov = |setting: f32, aspect: f32, ticked: bool| {
            fov_y_from_preference(setting * DEG_TO_RAD, fov_aspect(aspect, ticked))
        };
        for setting in [10.0, 90.0, 160.0] {
            let full = fov(setting, 16.0 / 9.0, false);
            for aspect in [21.0 / 9.0, 3440.0 / 1440.0, 32.0 / 9.0] {
                assert_eq!(fov(setting, aspect, true), full);
                assert_eq!(
                    fov(setting, aspect, false),
                    fov_y_from_preference(setting * DEG_TO_RAD, aspect)
                );
            }
            for aspect in [1.0, 4.0 / 3.0, 1.6, 16.0 / 9.0] {
                assert_eq!(fov(setting, aspect, true), fov(setting, aspect, false));
            }
        }
    }

    /// Clear until ticked; ticked, the box is saved in the profile's `[Render]` section and read
    /// back.
    #[test]
    fn the_box_is_clear_until_ticked_and_round_trips_through_the_profile() {
        use super::super::store;
        store::init();
        assert_eq!(
            store::inq_value(WIDE_SCREEN_VIEW),
            Some(PrefValue::Bool(false))
        );
        assert!(store::set_value(WIDE_SCREEN_VIEW, PrefValue::Bool(true)));
        let text = store::save().to_text();
        assert!(text.contains("WideScreenView=True\r\n"), "{text}");
        store::init();
        store::load(&UserPreferences::parse(&text).expect("the saved profile parses"));
        assert_eq!(
            store::inq_value(WIDE_SCREEN_VIEW),
            Some(PrefValue::Bool(true))
        );
        store::clear();
    }
}
