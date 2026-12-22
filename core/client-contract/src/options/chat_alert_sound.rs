//! Chat Alerts: the on/off and the volume of the chime the chat plays for a tell or a mention.
//!
//! This is this client's own option, not a retail one: the original had no alert sound. It is a
//! sound row of the Client page's Sound heading, after Interface Sounds, on the Horizon
//! interface's page alone, whose chat decides when the chime plays. Both preferences are
//! registered in the option value store ([`register`]) and saved in the profile's `[Sound]`
//! section; `Sound.ChatAlert=True` is on.

use crate::view::PrefValue;

/// `[Sound] ChatAlert`: whether the chime is heard. `True` is on.
pub const CHAT_ALERT: &str = crate::options::names::CHAT_ALERT;

/// `[Sound] ChatAlertVolume`: how loud the chime is, 0.0 to 1.0.
pub const CHAT_ALERT_VOLUME: &str = crate::options::names::CHAT_ALERT_VOLUME;

/// The row's caption, literal text: no string table has one.
pub const CAPTION: &str = "Chat Alerts";

/// What the row does, for its tooltip.
pub const NOTE: &str = "Play a chime for tells from other players, even when Pyreal is in the background. Enable mention alerts under Chat to include mentions.";

/// Register the two preferences in the option value store, off at full volume.
pub fn register() -> usize {
    usize::from(super::store::register_preference(
        CHAT_ALERT,
        PrefValue::Bool(false),
        super::store::DataType::Bool,
    )) + usize::from(super::store::register_preference(
        CHAT_ALERT_VOLUME,
        PrefValue::Float(1.0),
        super::store::DataType::Float,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::sheet::{self, PageId, Value};
    use crate::persist::preferences::UserPreferences;

    /// The row follows Interface Sounds under the Sound heading, off at full volume by default.
    #[test]
    fn the_row_follows_interface_sounds() {
        super::super::store::init();
        let row = sheet::row_of_preference(PageId::Client, CHAT_ALERT).expect("its row");
        assert_eq!(row.caption, CAPTION);
        assert_eq!(
            row.value,
            Value::Sound {
                on: CHAT_ALERT,
                volume: CHAT_ALERT_VOLUME,
            }
        );
        assert_eq!(
            row.default,
            Some(crate::options::config::PrefValueConst::Bool(false))
        );
        assert_eq!(row.volume_default, Some(1.0));
        let sound: Vec<&str> = sheet::page(PageId::Client).headings[0]
            .rows
            .iter()
            .map(|r| r.caption)
            .collect();
        let interface = sound.iter().position(|c| *c == "Interface Sounds").unwrap();
        assert_eq!(sound[interface + 1], CAPTION);
    }

    /// Registered, the two are saved under `[Sound]` and a saved profile brings them back.
    #[test]
    fn the_preferences_are_saved_under_sound_and_read_back() {
        super::super::store::clear();
        assert_eq!(register(), 2);
        assert_eq!(
            super::super::store::inq_value(CHAT_ALERT),
            Some(PrefValue::Bool(false))
        );
        assert!(super::super::store::set_value(
            CHAT_ALERT,
            PrefValue::Bool(true)
        ));
        assert!(super::super::store::set_value(
            CHAT_ALERT_VOLUME,
            PrefValue::Float(0.25)
        ));
        let text = super::super::store::save().to_text();
        let sound = text
            .split("[Sound]\r\n")
            .nth(1)
            .and_then(|s| s.split("\r\n[").next())
            .unwrap_or_else(|| panic!("no [Sound] section: {text}"));
        assert!(sound.contains("ChatAlert=True\r\n"), "{sound}");
        assert!(sound.contains("ChatAlertVolume=0.25"), "{sound}");
        super::super::store::clear();
        register();
        let ini = UserPreferences::parse(&text).expect("the saved profile parses");
        super::super::store::load(&ini);
        assert_eq!(
            super::super::store::inq_value(CHAT_ALERT),
            Some(PrefValue::Bool(true))
        );
        assert_eq!(
            super::super::store::inq_value(CHAT_ALERT_VOLUME),
            Some(PrefValue::Float(0.25))
        );
        super::super::store::clear();
    }
}
