//! `/rv`, RynthVision's command, read into what it asks.

use super::light::{self, Scope, Tone};
use crate::ui::gains::Gain;

/// What `/rv` alone and an unknown word are answered with.
pub const USAGE: &str =
    "/rv radar, slopes, water, traps, light, mark, gains or show. /rv light help and /rv mark help say more.";
pub const LIGHT_USAGE: &str = "/rv light [on or off], [0 to 100], [dungeons, indoors or everywhere], [white, torch or moon], [show], [status].";
pub const MARK_USAGE: &str = "/rv mark <name> marks where you stand. Also /rv mark target [name], list, remove <name>, rename <name> = <new name>, range <20 to 500>, on, off and show.";
const GAINS_USAGE: &str = "/rv gains [xp, lum or radiance] [on or off].";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    State,
    Show,
    Radar,
    Slopes,
    Water,
    Traps,
    Light(LightWord),
    Mark(MarkWord),
    /// One gain or all of them, turned on, off or over.
    Gains(Option<Gain>, Option<bool>),
    /// What to tell the player.
    Say(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightWord {
    /// On, off, or over.
    Switch(Option<bool>),
    Strength(u32),
    Scope(Scope),
    Tone(Tone),
    Show,
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkWord {
    Status,
    Show,
    List,
    Switch(bool),
    Range(u32),
    /// Where the character stands, and where the selected thing is.
    Here(String),
    Target(String),
    Remove(String),
    Rename(String, String),
}

fn on_off(word: &str) -> Option<bool> {
    match word {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// The words after `/rv`.
#[must_use]
pub fn read(line: &str) -> Word {
    let line = line.trim();
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match first.to_ascii_lowercase().as_str() {
        "" => Word::State,
        "show" | "window" | "settings" => Word::Show,
        "help" | "?" => Word::Say(USAGE.to_owned()),
        "radar" | "ring" => Word::Radar,
        "slopes" | "slope" => Word::Slopes,
        "water" => Word::Water,
        "traps" | "trap" => Word::Traps,
        "light" => light_word(rest).map_or_else(Word::Say, Word::Light),
        "mark" | "marker" | "markers" => mark_word(rest).map_or_else(Word::Say, Word::Mark),
        "gains" => gains_word(rest),
        _ => Word::Say(format!("Unknown '/rv {first}'. {USAGE}")),
    }
}

fn gains_word(rest: &str) -> Word {
    let lower = rest.to_ascii_lowercase();
    let mut words = lower.split_whitespace().peekable();
    let gain = match words.peek().copied() {
        Some("xp" | "experience") => Some(Gain::Experience),
        Some("lum" | "luminance") => Some(Gain::Luminance),
        Some("radiance") => Some(Gain::Radiance),
        _ => None,
    };
    if gain.is_some() {
        words.next();
    }
    match (words.next(), words.next()) {
        (None, _) => Word::Gains(gain, None),
        (Some(w), None) if on_off(w).is_some() => Word::Gains(gain, on_off(w)),
        _ => Word::Say(GAINS_USAGE.to_owned()),
    }
}

fn light_word(rest: &str) -> Result<LightWord, String> {
    let lower = rest.to_ascii_lowercase();
    let (first, more) = lower
        .split_once(char::is_whitespace)
        .unwrap_or((&lower, ""));
    if let Some(on) = on_off(first) {
        return Ok(LightWord::Switch(Some(on)));
    }
    if let Some(scope) = Scope::parse(first) {
        return Ok(LightWord::Scope(scope));
    }
    if let Some(tone) = Tone::parse(first) {
        return Ok(LightWord::Tone(tone));
    }
    if let Ok(n) = first.trim_end_matches('%').parse::<i64>() {
        return u32::try_from(n)
            .ok()
            .filter(|n| *n <= light::STRENGTH.1)
            .map(LightWord::Strength)
            .ok_or_else(|| format!("Strength {n} is outside 0 to 100."));
    }
    match first {
        "" | "toggle" => Ok(LightWord::Switch(None)),
        "show" | "window" | "settings" => Ok(LightWord::Show),
        "status" | "?" => Ok(LightWord::Status),
        "help" => Err(LIGHT_USAGE.to_owned()),
        "color" | "colour" => Tone::parse(more.trim())
            .map(LightWord::Tone)
            .ok_or_else(|| "The light is white, torch or moon.".to_owned()),
        _ => Err(format!("Unknown '/rv light {first}'. {LIGHT_USAGE}")),
    }
}

/// `<name> = <value>`, split at the last `=`.
fn pair(rest: &str) -> Option<(String, String)> {
    let (name, value) = rest.rsplit_once('=')?;
    let (name, value) = (name.trim(), value.trim());
    (!name.is_empty() && !value.is_empty()).then(|| (name.to_owned(), value.to_owned()))
}

fn mark_word(line: &str) -> Result<MarkWord, String> {
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let first = first.to_ascii_lowercase();
    let named = |name: &str| line.eq_ignore_ascii_case(name);
    if line.is_empty() || named("status") {
        return Ok(MarkWord::Status);
    }
    if named("help") || named("?") {
        return Err(MARK_USAGE.to_owned());
    }
    if named("show") || named("window") {
        return Ok(MarkWord::Show);
    }
    if named("list") {
        return Ok(MarkWord::List);
    }
    if let Some(on) = on_off(&line.to_ascii_lowercase()) {
        return Ok(MarkWord::Switch(on));
    }
    match first.as_str() {
        "here" | "add" => Ok(MarkWord::Here(rest.to_owned())),
        "target" => Ok(MarkWord::Target(rest.to_owned())),
        "remove" | "delete" if rest.is_empty() => {
            Err("Name the marker: /rv mark remove <name>.".to_owned())
        }
        "remove" | "delete" => Ok(MarkWord::Remove(rest.to_owned())),
        "rename" => pair(rest)
            .map(|(a, b)| MarkWord::Rename(a, b))
            .ok_or_else(|| "Use /rv mark rename <name> = <new name>.".to_owned()),
        // RynthVision's, kept from being taken as a marker's name.
        "color" | "colour" => Err("Markers all have the same color.".to_owned()),
        "range" => rest
            .parse::<u32>()
            .map(|n| MarkWord::Range(n.clamp(20, 500)))
            .map_err(|_| "Use /rv mark range <20 to 500>.".to_owned()),
        _ => Ok(MarkWord::Here(line.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlays_and_the_window_are_single_words() {
        assert_eq!(read(""), Word::State);
        assert_eq!(read("Radar"), Word::Radar);
        assert_eq!(read(" slopes "), Word::Slopes);
        assert_eq!(read("water"), Word::Water);
        assert_eq!(read("show"), Word::Show);
        assert!(matches!(read("nope"), Word::Say(s) if s.starts_with("Unknown '/rv nope'")));
    }

    #[test]
    fn the_light_takes_a_strength_a_place_a_colour_or_a_switch() {
        let light = |s: &str| read(&format!("light {s}"));
        assert_eq!(light(""), Word::Light(LightWord::Switch(None)));
        assert_eq!(light("on"), Word::Light(LightWord::Switch(Some(true))));
        assert_eq!(light("55%"), Word::Light(LightWord::Strength(55)));
        assert_eq!(
            light("everywhere"),
            Word::Light(LightWord::Scope(Scope::Everywhere))
        );
        assert_eq!(light("moon"), Word::Light(LightWord::Tone(Tone::Moon)));
        assert_eq!(
            light("color Torch"),
            Word::Light(LightWord::Tone(Tone::Torch))
        );
        for (bad, says) in [
            ("120", "Strength 120 is outside"),
            ("-1", "Strength -1 is outside"),
            ("color", "The light is white"),
            ("color FF8040", "The light is white"),
            ("bright", "Unknown '/rv light bright'"),
        ] {
            assert!(
                matches!(light(bad), Word::Say(s) if s.starts_with(says)),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_mark_is_a_name_unless_it_is_a_word_of_its_own() {
        let mark = |s: &str| read(&format!("mark {s}"));
        let here = |s: &str| Word::Mark(MarkWord::Here(s.to_owned()));
        assert_eq!(mark(""), Word::Mark(MarkWord::Status));
        assert_eq!(mark("list"), Word::Mark(MarkWord::List));
        assert_eq!(mark("Good Drop"), here("Good Drop"));
        assert_eq!(mark("list of drops"), here("list of drops"));
        assert_eq!(mark("on the hill"), here("on the hill"));
        assert_eq!(mark("here"), here(""));
        assert_eq!(mark("range 9999"), Word::Mark(MarkWord::Range(500)));
        assert_eq!(
            mark("rename a = b = c"),
            Word::Mark(MarkWord::Rename("a = b".into(), "c".into()))
        );
        assert!(matches!(mark("color Drop = red"), Word::Say(_)));
        assert!(matches!(mark("rename Drop"), Word::Say(_)));
    }

    #[test]
    fn gains_turn_over_together_or_one_by_one() {
        assert_eq!(read("gains"), Word::Gains(None, None));
        assert_eq!(read("gains off"), Word::Gains(None, Some(false)));
        assert_eq!(
            read("gains lum on"),
            Word::Gains(Some(Gain::Luminance), Some(true))
        );
        assert!(matches!(read("gains gold"), Word::Say(_)));
    }
}
