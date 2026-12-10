//! RynthSuite's Theme, saved for this PC: Pyreal's Theme, whose colours come from the colour
//! scheme, or Custom, the player's own eight colours on the RynthSuite Settings window's Interface
//! tab.

use pyreal_rynthai_panel::theme::{Custom, Theme};

/// The Theme's key: `pyreal` or `custom`.
pub const THEME_KEY: &str = "rynth-theme";
/// The eight colours' keys, in the Interface tab's order.
pub const COLOUR_KEYS: [&str; 8] = [
    "rynth-colour-accent",
    "rynth-colour-highlight",
    "rynth-colour-background",
    "rynth-colour-title-bars",
    "rynth-colour-buttons",
    "rynth-colour-borders",
    "rynth-colour-text",
    "rynth-colour-muted-text",
];

/// The Theme and the player's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    pub custom: bool,
    /// The player's colours, once Custom has been picked.
    pub colours: Option<Custom>,
}

/// Pyreal's Theme's colours as the interface's own look draws them.
#[must_use]
pub fn own() -> Custom {
    let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
    Custom::from_all([t.accent, t.hi, t.bg, t.title, t.key, t.line, t.text, t.dim])
}

/// `#RRGGBB` as an opaque colour.
#[must_use]
pub fn parse(value: &str) -> Option<u32> {
    let hex = value.trim().trim_start_matches('#');
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
        .map(|c| c | 0xFF00_0000)
}

/// `colour` as `#RRGGBB`.
#[must_use]
pub fn word(colour: u32) -> String {
    format!("#{:06X}", colour & 0x00FF_FFFF)
}

impl Settings {
    /// The player's colours while the Theme is Custom.
    #[must_use]
    pub fn custom(&self) -> Option<&Custom> {
        self.colours.as_ref().filter(|_| self.custom)
    }

    /// Takes the setting `key`'s value; false for a key not its own.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        if key == THEME_KEY {
            self.custom = value.trim() == "custom";
            return true;
        }
        let Some(i) = COLOUR_KEYS.iter().position(|k| *k == key) else {
            return false;
        };
        if let Some(c) = parse(value) {
            let mut all = self.colours.unwrap_or_else(own).all();
            all[i] = c;
            self.colours = Some(Custom::from_all(all));
        }
        true
    }

    /// The settings file's lines.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{THEME_KEY}={}\n",
            if self.custom { "custom" } else { "pyreal" }
        );
        if let Some(c) = self.colours {
            for (key, colour) in COLOUR_KEYS.iter().zip(c.all()) {
                text.push_str(&format!("{key}={}\n", word(colour)));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_and_colours_are_read_back_from_their_lines() {
        let mut s = Settings::default();
        assert!(s.custom().is_none());
        assert!(s.set(THEME_KEY, "custom"));
        assert!(s.set(COLOUR_KEYS[2], "#102030"));
        assert!(!s.set("colour-scheme", "horizon"));
        let c = s.custom().expect("custom");
        assert_eq!(c.background, 0xFF10_2030);
        assert_eq!(
            c.accent,
            own().accent,
            "an unset colour starts from Pyreal's"
        );
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("key=value");
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
        assert!(s.set(THEME_KEY, "pyreal"));
        assert!(
            s.custom().is_none(),
            "Pyreal's Theme keeps the colours but draws its own"
        );
        assert_eq!(parse("zz0000"), None);
        assert_eq!(parse(" 5bd6c8 "), Some(0xFF5B_D6C8));
    }
}
