//! Slow Down in the Background: whether the client draws about two frames a second while its
//! window is not the active one. This client's own box, saved in the profile like any other and
//! read by the frame pace every frame.
//!
//! The key is the one this box used before, so a saved True still turns it on; so does a frame
//! rate saved while it was a menu of rates.

use crate::view::PrefValue;

/// `[Display] SlowDownInBackground`: whether frames slow down while the window is in the
/// background.
pub const SLOW_DOWN_IN_BACKGROUND: &str = crate::options::names::DISPLAY_SLOW_DOWN_IN_BACKGROUND;

/// The box's caption.
pub const CAPTION: &str = "Limit Background FPS";

/// What the box does, for the row's tooltip.
pub const NOTE: &str =
    "Limit Pyreal to about 2 FPS in the background to save power and reduce heat. Return to full \
     speed when the window is active.";

/// The milliseconds between frames while slowed: about two a second.
pub const SLOWED_FRAME_MS: u32 = 500;

/// Whether the box is ticked until the player ticks it.
pub const DEFAULT: bool = false;

/// Whether `name` is the box.
#[must_use]
pub fn is_slow_down_in_background(name: &str) -> bool {
    name.eq_ignore_ascii_case(SLOW_DOWN_IN_BACKGROUND)
}

/// The box's value for a word the store's own reading refused: Off, or a frame rate saved while
/// this was a menu, which turns it on. `None` for another name or another word.
#[must_use]
pub fn parse_old_value(name: &str, raw: &str) -> Option<bool> {
    if !is_slow_down_in_background(name) {
        return None;
    }
    let word = raw.trim();
    if word.eq_ignore_ascii_case("off") {
        return Some(false);
    }
    let rate: u32 = word
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    Some(rate > 0)
}

/// Register the box in the option value store, at [`DEFAULT`].
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        SLOW_DOWN_IN_BACKGROUND,
        PrefValue::Bool(DEFAULT),
        super::store::DataType::Bool,
    ))
}

/// The milliseconds between frames the store asks for in the background; `None` for full speed.
#[must_use]
pub fn frame_ms() -> Option<u32> {
    matches!(
        super::store::inq_value(SLOW_DOWN_IN_BACKGROUND),
        Some(PrefValue::Bool(true))
    )
    .then_some(SLOWED_FRAME_MS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::preferences::UserPreferences;

    /// Ticked, the box is saved in the profile's `[Display]` section and read back; a saved True,
    /// or a rate saved while this was a menu of rates, reads as on, and False or Off as off.
    #[test]
    fn the_box_round_trips_through_the_profile_and_old_values_read_back() {
        use super::super::store;
        store::init();
        assert_eq!(frame_ms(), None, "full speed until the player ticks it");

        assert!(store::set_value(
            SLOW_DOWN_IN_BACKGROUND,
            PrefValue::Bool(true)
        ));
        assert_eq!(frame_ms(), Some(500));
        let text = store::save().to_text();
        let display = text
            .split("[Display]\r\n")
            .nth(1)
            .and_then(|s| s.split("\r\n[").next())
            .unwrap_or_else(|| panic!("no [Display] section: {text}"));
        assert!(
            display.contains("SlowDownInBackground=True\r\n"),
            "{display}"
        );
        store::init();
        assert_eq!(frame_ms(), None);
        store::load(&UserPreferences::parse(&text).expect("the saved profile parses"));
        assert_eq!(frame_ms(), Some(500));

        for (old, on) in [
            ("True", true),
            ("False", false),
            ("30 FPS", true),
            ("5", true),
            ("Off", false),
        ] {
            store::init();
            assert!(store::set_value(
                SLOW_DOWN_IN_BACKGROUND,
                PrefValue::Bool(!on)
            ));
            let ini =
                UserPreferences::parse(&format!("[Display]\r\nSlowDownInBackground={old}\r\n"))
                    .expect("the old profile parses");
            assert_eq!(store::load(&ini), (1, 0), "{old}");
            assert_eq!(frame_ms().is_some(), on, "{old}");
        }
        assert_eq!(parse_old_value(SLOW_DOWN_IN_BACKGROUND, "Sometimes"), None);
        assert_eq!(parse_old_value("Display.Other", "30"), None);
        store::clear();
    }
}
