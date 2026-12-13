//! The automation part of a report: the character's automation log, its last-stop record and the
//! plugin consoles' recent lines, each under a header line, scrubbed and kept to the part's size
//! from the end. The client reads the files; this only puts the text together.
//!
//! ```text
//! === automation log: Ethangar.log ===
//! 2026-12-12 14:02:01.120 decision Combat: attacking Drudge Slinker.
//! === last stop: Ethangar.last-stop.txt ===
//! ...
//! === plugin console: pyreal.metas ===
//! ...
//! ```

use super::scrub::Scrubber;

/// What each section holds, as its header names it.
pub mod what {
    pub const LOG: &str = "automation log";
    pub const LAST_STOP: &str = "last stop";
    pub const CONSOLE: &str = "plugin console";
}

/// One section: what it is, its file or plugin name, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub what: &'static str,
    pub name: String,
    pub text: String,
}

/// A section's header line.
#[must_use]
pub fn header(what: &str, name: &str) -> String {
    format!("=== {what}: {name} ===\n")
}

/// The part: each section under its header, scrubbed, with no NUL bytes; past `max` bytes the end
/// is kept, from a line's start, under the header of the section it starts in.
#[must_use]
pub fn part(sections: &[Section], s: &Scrubber, max: usize) -> String {
    let mut out = String::new();
    let mut starts = Vec::new();
    for sec in sections {
        let name = s.scrub(&sec.name).replace('\n', " ");
        starts.push((out.len(), sec.what, name.clone()));
        out.push_str(&header(sec.what, &name));
        let mut body = s.scrub(&sec.text.replace('\0', ""));
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        out.push_str(&body);
    }
    if out.len() <= max {
        return out;
    }
    // The longest header that could be pinned, so the whole stays within `max`.
    let pin_room = starts
        .iter()
        .map(|(_, what, name)| cut_header(what, name).len())
        .max()
        .unwrap_or(0);
    let kept = tail(&out, max.saturating_sub(pin_room));
    let at = out.len() - kept.len();
    match starts.iter().rev().find(|(start, _, _)| *start <= at) {
        Some((start, what, name)) if *start < at => format!("{}{kept}", cut_header(what, name)),
        _ => kept.to_owned(),
    }
}

/// The header pinned over a section whose start was left out.
fn cut_header(what: &str, name: &str) -> String {
    header(what, &format!("{name}, its start left out"))
}

/// The end of `text`, at most `max` bytes, from a line's start where one is near.
fn tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut at = text.len() - max;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let rest = &text[at..];
    rest.find('\n').map_or(rest, |n| &rest[n + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections() -> Vec<Section> {
        vec![
            Section {
                what: what::LOG,
                name: "Ethangar.log".into(),
                text: "12:00:01\tdecision\tCombat: attacking Drudge Slinker.\n".into(),
            },
            Section {
                what: what::LAST_STOP,
                name: "Ethangar.last-stop.txt".into(),
                text: "12:00:09\tstop\tStopped by you.".into(),
            },
            Section {
                what: what::CONSOLE,
                name: "pyreal.metas".into(),
                text: "state Start\n".into(),
            },
        ]
    }

    #[test]
    fn each_section_is_under_its_own_header_in_order() {
        let text = part(&sections(), &Scrubber::new(), 1 << 20);
        assert_eq!(
            text,
            "=== automation log: Ethangar.log ===\n\
             12:00:01\tdecision\tCombat: attacking Drudge Slinker.\n\
             === last stop: Ethangar.last-stop.txt ===\n\
             12:00:09\tstop\tStopped by you.\n\
             === plugin console: pyreal.metas ===\n\
             state Start\n"
        );
    }

    #[test]
    fn the_part_is_scrubbed_and_holds_no_nul() {
        let mut s = Scrubber::new();
        s.account("secretacct").home("/Users/someone");
        let secs = vec![Section {
            what: what::LOG,
            name: "Ethangar.log".into(),
            text: "logged in as secretacct\0 from 203.0.113.9\nread /Users/someone/x.nav\n".into(),
        }];
        let text = part(&secs, &s, 1 << 20);
        assert!(!text.contains("secretacct"), "{text}");
        assert!(!text.contains("203.0.113.9"), "{text}");
        assert!(!text.contains("/Users/someone"), "{text}");
        assert!(!text.contains('\0'));
        assert!(text.contains("Ethangar"), "a character's name stays");
    }

    #[test]
    fn a_long_part_keeps_its_end_under_the_header_it_starts_in() {
        let lines: String = (0..1000).map(|i| format!("line {i:04}\n")).collect();
        let secs = vec![
            Section {
                what: what::LOG,
                name: "Ethangar.log".into(),
                text: lines,
            },
            Section {
                what: what::LAST_STOP,
                name: "Ethangar.last-stop.txt".into(),
                text: "stop\n".into(),
            },
        ];
        let max = 2000;
        let text = part(&secs, &Scrubber::new(), max);
        assert!(text.len() <= max, "{}", text.len());
        let pinned = "=== automation log: Ethangar.log, its start left out ===\nline ";
        assert!(text.starts_with(pinned), "{text}");
        assert!(text.ends_with("line 0999\n=== last stop: Ethangar.last-stop.txt ===\nstop\n"));
        assert!(!text.contains("line 0000"));
    }

    #[test]
    fn a_part_cut_on_a_header_needs_no_pinned_one() {
        let secs = vec![
            Section {
                what: what::LOG,
                name: "a.log".into(),
                text: "x".repeat(500),
            },
            Section {
                what: what::LAST_STOP,
                name: "a.last-stop.txt".into(),
                text: "stop\n".into(),
            },
        ];
        let text = part(&secs, &Scrubber::new(), 100);
        assert_eq!(text, "=== last stop: a.last-stop.txt ===\nstop\n");
    }
}
