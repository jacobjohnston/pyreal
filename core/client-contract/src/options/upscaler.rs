//! Which upscaler rebuilds the world's picture at the frame's size, Upscaler: a menu under Quality,
//! Automatic, Pyreal, DLSS or FSR. It is registered with the effects
//! ([`super::fidelity::register`]); the profile keeps a choice the player made, and leaves out one
//! still [`DEFAULT`] ([`super::fidelity::left_out_of_save`]). No preset sets it.
//!
//! DLSS and FSR run on Windows only, so the menu offers them there; a profile naming one is read
//! anywhere, and the engine gives way to its own upscaler where the choice cannot run.

use crate::options::names::fidelity::UPSCALER;
use crate::view::PrefValue;

/// The menu's caption.
pub const CAPTION: &str = "Upscaler";

/// What the menu does, for the row's tooltip.
pub const NOTE: &str = "With Anti-Aliasing enabled, the selected method smooths the image at 100% \
     Render Scale and upscales it below 100%. Automatic uses MetalFX on Mac and Pyreal's temporal \
     upscaler elsewhere. DLSS requires Windows and an NVIDIA RTX card. FSR requires Windows and \
     uses FSR 4 on supported Radeon cards. Pyreal's temporal upscaler is the fallback. With \
     Anti-Aliasing off, lower render scales use spatial upscaling.";

/// MetalFX on a Mac, the engine's own elsewhere, stored as 0.
pub const AUTOMATIC: i32 = 0;

/// The engine's own temporal resolve.
pub const PYREAL: i32 = 1;

/// NVIDIA DLSS.
pub const DLSS: i32 = 2;

/// AMD FSR.
pub const FSR: i32 = 3;

/// The choice until the player changes it. A profile leaves a default out, so it stays as it is.
pub const DEFAULT: i32 = AUTOMATIC;

/// The greatest stored value.
pub const MOST: i32 = FSR;

/// Every choice, each with the value it is stored as.
pub const LEVELS: [(&str, i32); 4] = [
    ("Automatic", AUTOMATIC),
    ("Pyreal", PYREAL),
    ("DLSS", DLSS),
    ("FSR", FSR),
];

/// Whether this system's menu offers the choice stored as `value`: DLSS and FSR on Windows only.
#[must_use]
pub fn offered(value: i32) -> bool {
    cfg!(windows) || !matches!(value, DLSS | FSR)
}

/// Whether `name` is the menu.
#[must_use]
pub fn is_upscaler(name: &str) -> bool {
    name.eq_ignore_ascii_case(UPSCALER)
}

/// The stored value a word stands for: a choice's name, or a stored value's number. `None` for
/// another name or another word, which leaves the option as it was.
#[must_use]
pub fn parse_value(name: &str, raw: &str) -> Option<i32> {
    if !is_upscaler(name) {
        return None;
    }
    let word = raw.trim();
    if let Some((_, v)) = LEVELS.iter().find(|(l, _)| l.eq_ignore_ascii_case(word)) {
        return Some(*v);
    }
    word.parse().ok().filter(|v| (0..=MOST).contains(v))
}

/// The words for a value: the choice's name. `None` for any other name.
#[must_use]
pub fn convert_to_string(name: &str, v: &PrefValue) -> Option<String> {
    if !is_upscaler(name) {
        return None;
    }
    match v {
        PrefValue::Int(i) => LEVELS
            .iter()
            .find(|(_, v)| v == i)
            .map(|(l, _)| (*l).to_owned()),
        _ => None,
    }
}

/// The choices this system's menu offers, each as its words; `None` for any other name.
#[must_use]
pub fn choice_rows(name: &str) -> Option<Vec<super::store::Choice>> {
    if !is_upscaler(name) {
        return None;
    }
    Some(
        LEVELS
            .iter()
            .filter(|(_, value)| offered(*value))
            .map(|(label, value)| super::store::Choice {
                label: (*label).to_owned(),
                value: *value,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_read_by_name_or_stored_number_and_automatic_is_stored_as_zero() {
        assert_eq!(parse_value(UPSCALER, "dlss"), Some(DLSS));
        assert_eq!(parse_value(UPSCALER, " FSR "), Some(FSR));
        assert_eq!(parse_value(UPSCALER, "Pyreal"), Some(PYREAL));
        assert_eq!(parse_value(UPSCALER, "0"), Some(AUTOMATIC));
        assert_eq!(parse_value(UPSCALER, "4"), None);
        assert_eq!(parse_value(UPSCALER, "xess"), None);
        assert_eq!(parse_value("Fidelity.Other", "dlss"), None);
        assert_eq!(AUTOMATIC, 0);
        assert_eq!(
            convert_to_string(UPSCALER, &PrefValue::Int(FSR)).as_deref(),
            Some("FSR")
        );
    }

    #[test]
    fn dlss_and_fsr_are_offered_on_windows_only() {
        let labels: Vec<String> = choice_rows(UPSCALER)
            .unwrap()
            .into_iter()
            .map(|c| c.label)
            .collect();
        if cfg!(windows) {
            assert_eq!(labels, ["Automatic", "Pyreal", "DLSS", "FSR"]);
        } else {
            assert_eq!(labels, ["Automatic", "Pyreal"]);
        }
        assert!(choice_rows("Fidelity.Other").is_none());
    }
}
