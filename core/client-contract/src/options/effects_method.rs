//! Effects Method: how smoke, steam, fire, liquid and clouds are drawn, as the original effects,
//! enhanced, or enhanced with the volumetric ones kept beside them. This client's own menu, an
//! integer in the option value store. It stands where Volumetric Smoke, Living Flames and Cloud
//! Detail stood, and a profile from before it is carried over once ([`carry_over`]).

use crate::options::names::fidelity::{CLOUD_DETAIL, NO_LIVING_FLAMES, NO_VOLUMETRIC_SMOKE};
use crate::view::PrefValue;

/// `[Display] EffectsMethod`: how smoke, steam, fire, liquid and clouds are drawn.
pub const EFFECTS_METHOD: &str = crate::options::names::EFFECTS_METHOD;

/// The menu's caption.
pub const CAPTION: &str = "Effects Method";

/// What the menu does, for the row's tooltip.
pub const NOTE: &str = "Choose how smoke, steam, fire, liquid and clouds are drawn. Original uses the classic AC effects. Enhanced draws them lit and drifting at a low cost. Volumetric adds depth to acid clouds, swamp wisps and creatures of fire, and costs the most.";

/// Retail's pictures.
pub const ORIGINAL: i32 = 0;

/// The enhanced looks.
pub const ENHANCED: i32 = 1;

/// The enhanced looks, with the volumetric ones that are kept.
pub const VOLUMETRIC: i32 = 2;

/// The method until the player changes it: Enhanced, as the Medium preset has it.
pub const DEFAULT: i32 = ENHANCED;

/// The methods the menu offers, least first.
pub const METHODS: [&str; 3] = ["Original", "Enhanced", "Volumetric"];

/// Whether `name` is the menu.
#[must_use]
pub fn is_effects_method(name: &str) -> bool {
    name.eq_ignore_ascii_case(EFFECTS_METHOD)
}

/// The method a word stands for: its name or its number. `None` for another name or another word.
#[must_use]
pub fn parse_value(name: &str, raw: &str) -> Option<i32> {
    if !is_effects_method(name) {
        return None;
    }
    let word = raw.trim();
    if let Some(i) = METHODS.iter().position(|s| s.eq_ignore_ascii_case(word)) {
        return i32::try_from(i).ok();
    }
    word.parse()
        .ok()
        .filter(|v| (ORIGINAL..=VOLUMETRIC).contains(v))
}

/// The words for a value: the method's name. `None` for any other name.
#[must_use]
pub fn convert_to_string(name: &str, v: &PrefValue) -> Option<String> {
    if !is_effects_method(name) {
        return None;
    }
    match v {
        PrefValue::Int(i) => usize::try_from(*i)
            .ok()
            .and_then(|i| METHODS.get(i))
            .map(|s| (*s).to_owned()),
        _ => None,
    }
}

/// The methods the menu offers, each as its words; `None` for any other name.
#[must_use]
pub fn choice_rows(name: &str) -> Option<Vec<super::store::Choice>> {
    if !is_effects_method(name) {
        return None;
    }
    Some(
        (ORIGINAL..=VOLUMETRIC)
            .zip(METHODS)
            .map(|(value, label)| super::store::Choice {
                label: label.to_owned(),
                value,
            })
            .collect(),
    )
}

/// Register the menu in the option value store, at [`DEFAULT`].
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        EFFECTS_METHOD,
        PrefValue::Int(DEFAULT),
        super::store::DataType::UInt,
    ))
}

/// The method the store holds: 0 Original, 1 Enhanced, 2 Volumetric. Enhanced until the store
/// says otherwise.
#[must_use]
pub fn method() -> i32 {
    match super::store::inq_value(EFFECTS_METHOD) {
        Some(PrefValue::Int(v)) if (ORIGINAL..=VOLUMETRIC).contains(&v) => v,
        _ => DEFAULT,
    }
}

/// The method a profile of the player's own from before the menu stands for, from what `read`
/// holds: Original when Volumetric Smoke, Living Flames and Cloud Detail were all off, and
/// Enhanced when any was on.
#[must_use]
pub fn carried_over(read: impl Fn(&str) -> Option<PrefValue>) -> i32 {
    let smoke = read(NO_VOLUMETRIC_SMOKE) != Some(PrefValue::Bool(true));
    let flames = read(NO_LIVING_FLAMES) != Some(PrefValue::Bool(true));
    let clouds = read(CLOUD_DETAIL) != Some(PrefValue::Int(super::cloud_detail::OFF));
    if smoke || flames || clouds {
        ENHANCED
    } else {
        ORIGINAL
    }
}

/// Carries a profile from before the menu over, once the store has read it: `ini` is the
/// profile, and one that names the menu is left as it is. A profile that held one of 0.6.1's
/// quality presets ([`super::fidelity::PRESET_VALUES_0_6_1`]) takes today's preset whole, God
/// Rays and Portal Style with it; any other keeps the levels it names and takes its method from
/// the settings the menu replaced ([`carried_over`]). The app calls it after reading the
/// profile, never after a later load of a few keys.
pub fn carry_over(ini: &crate::persist::preferences::UserPreferences) {
    let named = |name: &str| {
        ini.entries
            .iter()
            .any(|(key, _)| key.trim().eq_ignore_ascii_case(name))
    };
    if named(EFFECTS_METHOD) {
        return;
    }
    // What 0.6.1 held: God Rays left out of its profile was at that release's default, Low.
    let read = |name: &str| {
        if super::god_rays::is_god_rays(name) && !named(name) {
            Some(PrefValue::Int(super::god_rays::LOW))
        } else {
            super::store::inq_value(name)
        }
    };
    match super::fidelity::PRESETS
        .into_iter()
        .find(|p| p.in_use_0_6_1(read))
    {
        Some(preset) => {
            for (name, value) in preset.values() {
                super::store::set_value(name, value);
            }
        }
        None => {
            super::store::set_value(EFFECTS_METHOD, PrefValue::Int(carried_over(read)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::fidelity::{preset_in_use, PRESETS, PRESET_VALUES_0_6_1};
    use crate::options::names::fidelity::{GOD_RAYS, NO_WIND};
    use crate::options::store;
    use crate::persist::preferences::UserPreferences;

    /// A profile as 0.6.1 wrote it on preset `preset`: the store's own spelling of each value
    /// the preset set then, with `changed` in place of the preset's, no line for the menu, and
    /// none for God Rays when `names_god_rays` is false (it was at that release's default).
    fn profile_0_6_1(
        preset: usize,
        names_god_rays: bool,
        changed: &[(&str, PrefValue)],
    ) -> UserPreferences {
        store::init();
        for (name, values) in PRESET_VALUES_0_6_1 {
            let value = changed
                .iter()
                .find(|(n, _)| n == name)
                .map_or_else(|| values[preset].clone(), |(_, v)| v.clone());
            assert!(store::set_value(name, value), "{name}");
        }
        let text: String = store::save()
            .to_text()
            .split_inclusive("\r\n")
            .filter(|line| !line.starts_with("EffectsMethod="))
            .filter(|line| names_god_rays || !line.starts_with("GodRays="))
            .collect();
        UserPreferences::parse(&text).expect("the profile parses")
    }

    /// A 0.6.1 profile on a preset is on the same preset afterwards, whether it named God Rays
    /// (as one does that ever saved another level) or left it at that release's default.
    #[test]
    fn a_0_6_1_profile_on_a_preset_becomes_todays_preset() {
        for preset in PRESETS {
            // 0.6.1 left God Rays out of a profile only at its default then, Low.
            let at_default = PRESET_VALUES_0_6_1.iter().any(|(name, values)| {
                *name == GOD_RAYS
                    && values[preset.0] == PrefValue::Int(crate::options::god_rays::LOW)
            });
            for names_god_rays in [true, false] {
                if !names_god_rays && !at_default {
                    continue;
                }
                let ini = profile_0_6_1(preset.0, names_god_rays, &[]);
                store::init();
                store::load(&ini);
                carry_over(&ini);
                assert_eq!(
                    preset_in_use(store::inq_value).map(|p| p.name()),
                    Some(preset.name()),
                    "God Rays named: {names_god_rays}"
                );
            }
        }
        store::clear();
    }

    /// A 0.6.1 profile of the player's own keeps the levels it names, and takes Enhanced when
    /// any of the three settings was on.
    #[test]
    fn a_0_6_1_profile_of_the_players_own_keeps_its_named_levels() {
        let ini = profile_0_6_1(5, true, &[(NO_WIND, PrefValue::Bool(true))]);
        store::init();
        store::load(&ini);
        carry_over(&ini);
        assert_eq!(preset_in_use(store::inq_value), None);
        assert_eq!(method(), ENHANCED);
        assert_eq!(
            store::inq_value(GOD_RAYS),
            Some(PrefValue::Int(crate::options::god_rays::LOW))
        );
        store::clear();
    }

    /// Loading a few keys over a profile that is already read (as `--set-at` does) leaves the
    /// method as it is.
    #[test]
    fn a_later_load_of_one_key_leaves_the_method() {
        store::init();
        assert!(store::set_value(EFFECTS_METHOD, PrefValue::Int(VOLUMETRIC)));
        let one = UserPreferences::parse("[Fidelity]\r\nNoWind=True\r\n").expect("parses");
        store::load(&one);
        assert_eq!(method(), VOLUMETRIC);
        store::clear();
    }

    /// The method is written to the profile whatever it is, so the carry-over happens once.
    #[test]
    fn the_method_is_saved_even_at_its_default() {
        store::init();
        let text = store::save().to_text();
        assert!(text.contains("EffectsMethod=Enhanced\r\n"), "{text}");
        store::clear();
    }

    #[test]
    fn the_methods_read_by_name_or_number() {
        assert_eq!(parse_value(EFFECTS_METHOD, "original"), Some(ORIGINAL));
        assert_eq!(parse_value(EFFECTS_METHOD, "Volumetric"), Some(VOLUMETRIC));
        assert_eq!(parse_value(EFFECTS_METHOD, "1"), Some(ENHANCED));
        assert_eq!(parse_value(EFFECTS_METHOD, "3"), None);
        assert_eq!(parse_value("Display.Other", "original"), None);
        assert_eq!(
            convert_to_string(EFFECTS_METHOD, &PrefValue::Int(ENHANCED)).as_deref(),
            Some("Enhanced")
        );
        assert_eq!(choice_rows(EFFECTS_METHOD).map(|c| c.len()), Some(3));
    }

    #[test]
    fn a_profile_of_the_players_own_is_original_only_with_all_three_off() {
        let off = |name: &str| match name {
            NO_VOLUMETRIC_SMOKE | NO_LIVING_FLAMES => Some(PrefValue::Bool(true)),
            CLOUD_DETAIL => Some(PrefValue::Int(crate::options::cloud_detail::OFF)),
            _ => None,
        };
        assert_eq!(carried_over(off), ORIGINAL);
        let flames_on = |name: &str| match name {
            NO_LIVING_FLAMES => Some(PrefValue::Bool(false)),
            other => off(other),
        };
        assert_eq!(carried_over(flames_on), ENHANCED);
        assert_eq!(carried_over(|_| None), ENHANCED);
    }
}
