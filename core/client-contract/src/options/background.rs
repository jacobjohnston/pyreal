//! Limit Background FPS: the frame rate the client keeps while its window is not the active one,
//! a menu of Off, 15 FPS and 2 FPS saved in the profile like any other and read by the frame pace
//! every frame.
//!
//! The key is the one this was a box under, so a saved True reads as 2 FPS and a False as Off. A
//! rate the menu does not offer, from an earlier menu of rates, reads as 2 FPS, as the box took it.

use crate::view::PrefValue;

/// `[Display] SlowDownInBackground`: the frame rate while the window is in the background.
pub const SLOW_DOWN_IN_BACKGROUND: &str = crate::options::names::DISPLAY_SLOW_DOWN_IN_BACKGROUND;

/// The menu's caption.
pub const CAPTION: &str = "Limit Background FPS";

/// What the menu does, for the row's tooltip.
pub const NOTE: &str =
    "Limit Pyreal's FPS while another window is active to save power and reduce heat. Choose 15 \
     FPS to follow a second window beside the one you play in. A minimized window drops to 2 FPS \
     with either choice. Return to full speed when the window is active.";

/// Full speed in the background.
pub const OFF: i32 = 0;

/// The rate for a window watched beside another.
pub const WATCHED: i32 = 15;

/// The least rate, a saved True's, and a window's that can't be seen.
pub const LEAST: i32 = 2;

/// The menu's choices.
pub const CHOICES: [i32; 3] = [OFF, WATCHED, LEAST];

/// The choice until the player makes one.
pub const DEFAULT: i32 = OFF;

/// Whether `name` is the menu.
#[must_use]
pub fn is_slow_down_in_background(name: &str) -> bool {
    name.eq_ignore_ascii_case(SLOW_DOWN_IN_BACKGROUND)
}

fn label(rate: i32) -> String {
    if rate == OFF {
        "Off".to_owned()
    } else {
        format!("{rate} FPS")
    }
}

/// The value a word stands for: Off, a rate with or without its FPS, or the box's True or False.
/// `None` for another name or another word.
#[must_use]
pub fn parse_value(name: &str, raw: &str) -> Option<i32> {
    if !is_slow_down_in_background(name) {
        return None;
    }
    let word = raw.trim();
    if word.eq_ignore_ascii_case("off") || word.eq_ignore_ascii_case("false") {
        return Some(OFF);
    }
    if word.eq_ignore_ascii_case("true") {
        return Some(LEAST);
    }
    let rate: u32 = word
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    let offered = CHOICES.into_iter().find(|c| u32::try_from(*c) == Ok(rate));
    Some(offered.unwrap_or(LEAST))
}

/// The words for a value. `None` for any other name.
#[must_use]
pub fn convert_to_string(name: &str, v: &PrefValue) -> Option<String> {
    if !is_slow_down_in_background(name) {
        return None;
    }
    match v {
        PrefValue::Int(i) => Some(label(*i)),
        _ => None,
    }
}

/// The menu's choices; `None` for any other name.
#[must_use]
pub fn choice_rows(name: &str) -> Option<Vec<super::store::Choice>> {
    is_slow_down_in_background(name).then(|| {
        CHOICES
            .into_iter()
            .map(|rate| super::store::Choice {
                label: label(rate),
                value: rate,
            })
            .collect()
    })
}

/// Register the menu in the option value store, at [`DEFAULT`].
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        SLOW_DOWN_IN_BACKGROUND,
        PrefValue::Int(DEFAULT),
        super::store::DataType::UInt,
    ))
}

/// The milliseconds between frames the store asks for in the background, of a window that can't
/// be seen (`hidden`) the least rate's; `None` for full speed.
#[must_use]
pub fn frame_ms(hidden: bool) -> Option<u32> {
    let Some(PrefValue::Int(rate)) = super::store::inq_value(SLOW_DOWN_IN_BACKGROUND) else {
        return None;
    };
    let rate = u32::try_from(if hidden { rate.min(LEAST) } else { rate }).ok()?;
    (rate > 0).then(|| 1000_u32.div_ceil(rate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::preferences::UserPreferences;

    /// A choice is saved in the profile's `[Display]` section and read back; the box's True reads
    /// as 2 FPS, as does a rate the menu does not offer, and False or Off as full speed.
    #[test]
    fn the_menu_round_trips_through_the_profile_and_old_values_read_back() {
        use super::super::store;
        store::init();
        assert_eq!(frame_ms(false), None, "full speed until the player chooses");
        assert_eq!(frame_ms(true), None);

        for (rate, words, shown, hidden) in [
            (OFF, "Off", None, None),
            (WATCHED, "15 FPS", Some(67), Some(500)),
            (LEAST, "2 FPS", Some(500), Some(500)),
        ] {
            assert!(store::set_value(
                SLOW_DOWN_IN_BACKGROUND,
                PrefValue::Int(rate)
            ));
            assert_eq!(
                (frame_ms(false), frame_ms(true)),
                (shown, hidden),
                "{words}"
            );
            let text = store::save().to_text();
            let display = text
                .split("[Display]\r\n")
                .nth(1)
                .and_then(|s| s.split("\r\n[").next())
                .unwrap_or_else(|| panic!("no [Display] section: {text}"));
            assert!(
                display.contains(&format!("SlowDownInBackground={words}\r\n")),
                "{display}"
            );
            store::init();
            store::load(&UserPreferences::parse(&text).expect("the saved profile parses"));
            assert_eq!(frame_ms(false), shown, "{words}");
        }

        for (old, ms) in [
            ("True", Some(500)),
            ("False", None),
            ("30 FPS", Some(500)),
            ("5", Some(500)),
            ("15", Some(67)),
            ("0", None),
            ("Off", None),
        ] {
            store::init();
            let other = if ms.is_some() { OFF } else { LEAST };
            assert!(store::set_value(
                SLOW_DOWN_IN_BACKGROUND,
                PrefValue::Int(other)
            ));
            let ini =
                UserPreferences::parse(&format!("[Display]\r\nSlowDownInBackground={old}\r\n"))
                    .expect("the old profile parses");
            assert_eq!(store::load(&ini), (1, 0), "{old}");
            assert_eq!(frame_ms(false), ms, "{old}");
        }
        assert_eq!(parse_value(SLOW_DOWN_IN_BACKGROUND, "Sometimes"), None);
        assert_eq!(parse_value("Display.Other", "30"), None);
        store::clear();
    }
}
