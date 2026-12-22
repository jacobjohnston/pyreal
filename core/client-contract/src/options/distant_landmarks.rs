//! Which large objects are drawn past the nearby land, Distant Landmarks: a menu under Surfaces &
//! Detail, Off, Landmarks or All Buildings. It is registered with the effects
//! ([`super::fidelity::register`]); the profile keeps a level the player chose, and leaves out one
//! still [`DEFAULT`] ([`super::fidelity::left_out_of_save`]). No preset sets it.
//!
//! The stored value is 0 at Off, retail's drawing. The menu starts at Landmarks.

use crate::options::names::fidelity::DISTANT_LANDMARKS;
use crate::view::PrefValue;

/// The menu's caption.
pub const CAPTION: &str = "Distant Landmarks";

/// What the menu does, for the row's tooltip.
pub const NOTE: &str =
    "Show distant towers, arches, rock formations and other landmarks out to the terrain draw \
     distance. All Buildings includes houses and shops.";

/// Nothing past the nearby land, as retail draws it, stored as 0.
pub const OFF: i32 = 0;

/// The large objects.
pub const LANDMARKS: i32 = 1;

/// The large objects and every building.
pub const ALL_BUILDINGS: i32 = 2;

/// The level until the player changes it. A profile leaves a default out, so it stays as it is.
pub const DEFAULT: i32 = LANDMARKS;

/// The greatest stored value.
pub const MOST: i32 = ALL_BUILDINGS;

/// The levels the menu offers, least first, each with the value it is stored as.
pub const LEVELS: [(&str, i32); 3] = [
    ("Off", OFF),
    ("Landmarks", LANDMARKS),
    ("All Buildings", ALL_BUILDINGS),
];

/// Whether `name` is the menu.
#[must_use]
pub fn is_distant_landmarks(name: &str) -> bool {
    name.eq_ignore_ascii_case(DISTANT_LANDMARKS)
}

/// The stored value a word stands for: a level's name, or a stored value's number. `None` for
/// another name or another word, which leaves the option as it was.
#[must_use]
pub fn parse_value(name: &str, raw: &str) -> Option<i32> {
    if !is_distant_landmarks(name) {
        return None;
    }
    let word = raw.trim();
    if let Some((_, v)) = LEVELS.iter().find(|(l, _)| l.eq_ignore_ascii_case(word)) {
        return Some(*v);
    }
    word.parse().ok().filter(|v| (0..=MOST).contains(v))
}

/// The words for a value: the level's name. `None` for any other name.
#[must_use]
pub fn convert_to_string(name: &str, v: &PrefValue) -> Option<String> {
    if !is_distant_landmarks(name) {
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

/// The levels the menu offers, each as its words; `None` for any other name.
#[must_use]
pub fn choice_rows(name: &str) -> Option<Vec<super::store::Choice>> {
    if !is_distant_landmarks(name) {
        return None;
    }
    Some(
        LEVELS
            .iter()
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
    fn the_levels_read_by_name_or_stored_number_and_off_is_stored_as_zero() {
        assert_eq!(
            parse_value(DISTANT_LANDMARKS, "all buildings"),
            Some(ALL_BUILDINGS)
        );
        assert_eq!(parse_value(DISTANT_LANDMARKS, "Landmarks"), Some(LANDMARKS));
        assert_eq!(parse_value(DISTANT_LANDMARKS, "0"), Some(OFF));
        assert_eq!(parse_value(DISTANT_LANDMARKS, "3"), None);
        assert_eq!(parse_value("Fidelity.Other", "off"), None);
        assert_eq!(OFF, 0);
        assert_eq!(
            convert_to_string(DISTANT_LANDMARKS, &PrefValue::Int(LANDMARKS)).as_deref(),
            Some("Landmarks")
        );
        let rows = choice_rows(DISTANT_LANDMARKS).expect("the menu's rows");
        let labels: Vec<&str> = rows.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Off", "Landmarks", "All Buildings"]);
    }
}
