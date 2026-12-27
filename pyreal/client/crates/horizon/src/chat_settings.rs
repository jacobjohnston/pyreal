//! How the log reads, as this interface keeps it in its settings file: its text size,
//! timestamps, how many lines it keeps, whether bad language is hidden, the highlight of lines
//! that mention the player, and whether the chat is saved to a file.

/// The text size the log starts at, the size it had before it could be chosen.
pub const DEFAULT_TEXT_SIZE: f32 = 12.0;

/// The smallest and largest text sizes.
pub const TEXT_SIZES: (f32, f32) = (10.0, 24.0);

/// How many lines the log kept before it could be chosen.
pub const LINES_BEFORE: usize = 400;

/// The fewest and most lines the log may keep.
pub const LINES_KEPT: (usize, usize) = (400, 5000);

/// How a line's time is written before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Timestamps {
    #[default]
    Off,
    /// `14:05`.
    Minutes,
    /// `14:05:32`.
    Seconds,
    /// `2:05 PM`.
    TwelveHour,
}

impl Timestamps {
    /// Every choice, in the order Settings lists them.
    pub const ALL: [Self; 4] = [Self::Off, Self::Minutes, Self::Seconds, Self::TwelveHour];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Minutes => "14:05",
            Self::Seconds => "14:05:32",
            Self::TwelveHour => "2:05 PM",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minutes => "minutes",
            Self::Seconds => "seconds",
            Self::TwelveHour => "twelve-hour",
        }
    }

    /// The choice a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.word() == word.trim())
    }

    /// The time of day `secs` seconds after midnight, as this choice writes it; nothing when off.
    #[must_use]
    pub fn write(self, secs: i64) -> Option<String> {
        let s = secs.rem_euclid(86_400);
        let (h, m, sec) = (s / 3600, s / 60 % 60, s % 60);
        match self {
            Self::Off => None,
            Self::Minutes => Some(format!("{h:02}:{m:02}")),
            Self::Seconds => Some(format!("{h:02}:{m:02}:{sec:02}")),
            Self::TwelveHour => {
                let half = if h < 12 { "AM" } else { "PM" };
                let h12 = if h % 12 == 0 { 12 } else { h % 12 };
                Some(format!("{h12}:{m:02} {half}"))
            }
        }
    }
}

/// The colour of a highlighted mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Highlight {
    #[default]
    Gold,
    Green,
    Blue,
    Pink,
}

impl Highlight {
    /// Every colour, in the order Settings lists them.
    pub const ALL: [Self; 4] = [Self::Gold, Self::Green, Self::Blue, Self::Pink];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gold => "Gold",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Pink => "Pink",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Gold => "gold",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Pink => "pink",
        }
    }

    /// The colour a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.word() == word.trim())
    }

    /// The colour, as the log draws it.
    #[must_use]
    pub const fn argb(self) -> u32 {
        match self {
            Self::Gold => 0xFFF2_B541,
            Self::Green => 0xFF7C_E07C,
            Self::Blue => 0xFF7C_C4FF,
            Self::Pink => 0xFFFF_8FC8,
        }
    }
}

/// Which lines call for an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlertFor {
    Off,
    /// A tell someone sends the player.
    #[default]
    Tells,
    /// A tell, and another player's line that mentions the player.
    TellsAndMentions,
}

impl AlertFor {
    /// Every choice, in the order Settings lists them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Tells, Self::TellsAndMentions];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Tells => "Tells",
            Self::TellsAndMentions => "Tells and Mentions",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Tells => "tells",
            Self::TellsAndMentions => "tells-and-mentions",
        }
    }

    /// The choice a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.word() == word.trim())
    }

    /// Whether a tell, or a line that mentions the player, calls for the alert.
    #[must_use]
    pub const fn calls(self, tell: bool, mention: bool) -> bool {
        match self {
            Self::Off => false,
            Self::Tells => tell,
            Self::TellsAndMentions => tell || mention,
        }
    }
}

/// How the log reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatSettings {
    /// The text's size at Interface Scale 100%.
    pub text_size: f32,
    pub timestamps: Timestamps,
    pub lines_kept: usize,
    /// Bad language is starred out, in place of the character's own option.
    pub hide_bad_language: bool,
    /// Another player's line with the character's name in it is highlighted.
    pub highlight_name: bool,
    /// More words that highlight a line, as typed: commas between.
    pub also_highlight: String,
    pub highlight: Highlight,
    /// Every line is written to a file a day.
    pub save_log: bool,
    /// The lines that play the alert's chime.
    pub alert_sound: AlertFor,
    /// A rule is drawn under the death line of the creature the player fought or selected.
    pub target_death_line: bool,
    /// The commands that begin with what is typed are listed over the chat line.
    pub command_suggestions: bool,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            text_size: DEFAULT_TEXT_SIZE,
            timestamps: Timestamps::Off,
            lines_kept: 1000,
            hide_bad_language: false,
            highlight_name: true,
            also_highlight: String::new(),
            highlight: Highlight::Gold,
            save_log: false,
            alert_sound: AlertFor::Tells,
            target_death_line: false,
            command_suggestions: true,
        }
    }
}

impl ChatSettings {
    /// The log as it read before these settings, for a world that turns them off: the same size,
    /// no timestamps, no highlight, no file, no line after a kill, and as many lines; bad language
    /// and alerts as the player chose.
    #[must_use]
    pub fn before(&self) -> Self {
        Self {
            text_size: DEFAULT_TEXT_SIZE,
            timestamps: Timestamps::Off,
            lines_kept: LINES_BEFORE,
            hide_bad_language: self.hide_bad_language,
            highlight_name: false,
            also_highlight: String::new(),
            highlight: self.highlight,
            save_log: false,
            alert_sound: self.alert_sound,
            target_death_line: false,
            command_suggestions: self.command_suggestions,
        }
    }

    /// The words that highlight another player's line: the character's name when that is on,
    /// then the ones typed.
    #[must_use]
    pub fn mention_words(&self, me: &str) -> Vec<String> {
        let mut words = Vec::new();
        if self.highlight_name && !me.trim().is_empty() {
            words.push(me.trim().to_owned());
        }
        words.extend(
            self.also_highlight
                .split(',')
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned),
        );
        words
    }

    /// Every key and value, as the settings file writes them.
    #[must_use]
    pub fn entries(&self) -> Vec<(String, String)> {
        [
            ("chat-text-size", self.text_size.to_string()),
            ("chat-timestamps", self.timestamps.word().to_owned()),
            ("chat-lines-kept", self.lines_kept.to_string()),
            ("chat-hide-bad-language", self.hide_bad_language.to_string()),
            ("chat-highlight-name", self.highlight_name.to_string()),
            ("chat-also-highlight", self.also_highlight.clone()),
            ("chat-highlight-colour", self.highlight.word().to_owned()),
            ("chat-log", self.save_log.to_string()),
            ("chat-alert-sound", self.alert_sound.word().to_owned()),
            ("chat-target-death-line", self.target_death_line.to_string()),
            (
                "chat-command-suggestions",
                self.command_suggestions.to_string(),
            ),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .to_vec()
    }

    /// Set what the settings file's `key` names to `value`; `false` when the key is not one of
    /// these.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let value = value.trim();
        match key {
            "chat-text-size" => {
                if let Some(v) = crate::options::parse_in(value, TEXT_SIZES) {
                    self.text_size = v.round();
                }
            }
            "chat-timestamps" => {
                if let Some(t) = Timestamps::from_word(value) {
                    self.timestamps = t;
                }
            }
            "chat-lines-kept" => {
                if let Ok(n) = value.parse::<usize>() {
                    self.lines_kept = n.clamp(LINES_KEPT.0, LINES_KEPT.1);
                }
            }
            "chat-hide-bad-language" => {
                self.hide_bad_language = crate::options::parse_switch(value);
            }
            "chat-highlight-name" => self.highlight_name = crate::options::parse_switch(value),
            "chat-also-highlight" => self.also_highlight = value.chars().take(200).collect(),
            "chat-highlight-colour" => {
                if let Some(c) = Highlight::from_word(value) {
                    self.highlight = c;
                }
            }
            "chat-log" => self.save_log = crate::options::parse_switch(value),
            "chat-alert-sound" => {
                if let Some(a) = AlertFor::from_word(value) {
                    self.alert_sound = a;
                }
            }
            "chat-target-death-line" => {
                self.target_death_line = crate::options::parse_switch(value);
            }
            "chat-command-suggestions" => {
                self.command_suggestions = crate::options::parse_switch(value);
            }
            _ => return false,
        }
        true
    }
}

/// Where `word` stands in `text` as a whole word, any case: each match's first and last-plus-one
/// character.
#[must_use]
pub fn find_word(text: &str, word: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let want: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    if want.is_empty() || want.len() > chars.len() {
        return out;
    }
    let edge = |c: Option<&char>| c.is_none_or(|c| !c.is_alphanumeric());
    for i in 0..=chars.len() - want.len() {
        let same = chars[i..i + want.len()]
            .iter()
            .zip(&want)
            .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
        if same
            && edge(i.checked_sub(1).and_then(|j| chars.get(j)))
            && edge(chars.get(i + want.len()))
        {
            out.push((i, i + want.len()));
        }
    }
    out
}

/// The civil date of the day `days` days after 1970-01-01: year, month and day.
#[must_use]
pub fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// A name made safe for a folder's name: letters, digits, spaces, dots, dashes and underscores
/// kept, anything else made an underscore.
#[must_use]
pub fn folder_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_matches('.').trim().to_owned();
    if safe.is_empty() {
        "Unknown".to_owned()
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_read_back_and_are_held_to_their_ranges() {
        let mut s = ChatSettings {
            text_size: 16.0,
            timestamps: Timestamps::TwelveHour,
            lines_kept: 2000,
            hide_bad_language: true,
            highlight_name: false,
            also_highlight: "Kael, buffs".into(),
            highlight: Highlight::Blue,
            save_log: true,
            alert_sound: AlertFor::TellsAndMentions,
            target_death_line: false,
            command_suggestions: false,
        };
        let mut back = ChatSettings::default();
        for (k, v) in s.entries() {
            assert!(back.set(&k, &v), "{k}");
        }
        assert_eq!(back, s);
        assert!(s.set("chat-text-size", "99"));
        assert!((s.text_size - TEXT_SIZES.1).abs() < f32::EPSILON);
        assert!(s.set("chat-lines-kept", "10"));
        assert_eq!(s.lines_kept, LINES_KEPT.0);
        assert!(!s.set("chat-input", "modern"));
    }

    #[test]
    fn the_line_after_a_target_s_death_is_off_until_turned_on_and_off_where_a_world_says() {
        let mut s = ChatSettings::default();
        assert!(!s.target_death_line);
        assert!(s.set("chat-target-death-line", "true"));
        assert!(s.target_death_line);
        assert!(!s.before().target_death_line);
    }

    #[test]
    fn timestamps_write_the_time_of_day_as_chosen() {
        let t = 14 * 3600 + 5 * 60 + 32;
        assert_eq!(Timestamps::Off.write(t), None);
        assert_eq!(Timestamps::Minutes.write(t).as_deref(), Some("14:05"));
        assert_eq!(Timestamps::Seconds.write(t).as_deref(), Some("14:05:32"));
        assert_eq!(Timestamps::TwelveHour.write(t).as_deref(), Some("2:05 PM"));
        assert_eq!(
            Timestamps::TwelveHour.write(300).as_deref(),
            Some("12:05 AM")
        );
        assert_eq!(
            Timestamps::Minutes.write(86_400 + 60).as_deref(),
            Some("00:01")
        );
    }

    #[test]
    fn a_mention_is_a_whole_word_in_any_case() {
        assert_eq!(find_word("hey tester, heal?", "Tester"), [(4, 10)]);
        assert!(find_word("Testers unite", "Tester").is_empty());
        assert!(find_word("protester", "Tester").is_empty());
        assert_eq!(find_word("Sir Kael of Rithwic", "kael"), [(4, 8)]);
        let s = ChatSettings {
            also_highlight: " Kael ,, buffs".into(),
            ..ChatSettings::default()
        };
        assert_eq!(s.mention_words("Tester"), ["Tester", "Kael", "buffs"]);
        assert!(s.before().mention_words("Tester").is_empty());
    }

    #[test]
    fn a_day_number_is_its_calendar_date_and_a_name_is_safe_for_a_folder() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(20_781), (2026, 11, 24));
        assert_eq!(civil_date(-1), (1969, 12, 31));
        assert_eq!(folder_name("Leafcull / Main"), "Leafcull _ Main");
        assert_eq!(folder_name(".."), "Unknown");
    }
}
