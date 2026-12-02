//! `@way` (also `/way`, `@waypoint` and the short `@wp`), this client's own waypoint command.
//! Retail has none; the Decal plugins' arrows (GoArrow's) had one, and it reads places the way
//! they did.
//!
//! A place is written as the game writes one, `41.6N 33.9E`, the two halves in either order, with
//! or without the space or a comma between them. `here` is where the character stands and `target`
//! where the selected object stands; `@wp` alone is `here`, `@way` alone says where the waypoint
//! is. Words after the place name the waypoint. Nothing is sent: the interface keeps the waypoint
//! and points the way to it. This module holds the command's words.

/// What a typed `@way` asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum WaypointCommand {
    /// Say where the waypoint is, or that there is none.
    Show,
    /// Point the way to `ns`, `ew` (north and east positive), under `name` if one was given.
    Set {
        ns: f64,
        ew: f64,
        name: Option<String>,
    },
    /// Stop pointing the way.
    Clear,
    /// `@travel`: open the Travel window, looking for what was typed after it.
    Travel(String),
}

/// A place only the game knows, which a typed `here` or `target` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// Where the character stands.
    Here,
    /// Where the selected object stands.
    Target,
}

/// What a typed `@wp` or `@way` asks for, read before the game says where a [`Spot`] is.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    /// What the interface does as it is.
    Command(WaypointCommand),
    /// A waypoint at `spot`, under `name` if one was given.
    At { spot: Spot, name: Option<String> },
}

/// How far from the middle of the map a place may be, either way, in the game's coordinates.
pub const FURTHEST: f64 = 102.0;

/// The longest name a waypoint keeps, in characters.
pub const LONGEST_NAME: usize = 60;

/// What `@way` takes: the tail of every refusal.
pub const USAGE: &str = "Type @way and a place such as 41.6N 33.9E, here for where you stand or \
                         target for what you have selected. A name may follow. Type @way clear to \
                         clear it.";

/// What `@wp` takes: the tail of every refusal.
pub const WP_USAGE: &str =
    "Type @wp for where you stand, @wp target for what you have selected or \
                            @wp and a place such as 41.6N 33.9E. A name may follow. Type @wp \
                            clear to clear it.";

/// The answer when the interface keeps no waypoints.
pub const NO_INTERFACE: &str = "Waypoints need the interface.";

/// The refusal of `here` or `target` while the character is in no place: between worlds or in
/// portal space.
pub const NOWHERE: &str = "Your character is not in the world yet.";

/// The refusal of `here` or `target` in a dungeon, whose coordinates are not where it lies.
pub const IN_DUNGEON: &str = "A waypoint can't be set in a dungeon, which has no place on the map.";

/// The refusal of `target` with nothing selected.
pub const NOTHING_SELECTED: &str = "Nothing is selected. Select something and type it again.";

/// Read a typed `@way`'s words, joined as they were typed; `wp` when it was typed as `@wp`, which
/// alone means `here`. `Err` is the one line that says what was wrong.
///
/// # Errors
///
/// Words that hold no place, or a place off the map.
pub fn read(line: &str, wp: bool) -> Result<Typed, String> {
    let usage = if wp { WP_USAGE } else { USAGE };
    let line = line.trim();
    if line.is_empty() {
        return Ok(if wp {
            Typed::At {
                spot: Spot::Here,
                name: None,
            }
        } else {
            Typed::Command(WaypointCommand::Show)
        });
    }
    let is = |words: &[&str]| words.iter().any(|w| line.eq_ignore_ascii_case(w));
    if is(&["show", "where"]) {
        return Ok(Typed::Command(WaypointCommand::Show));
    }
    if is(&["clear", "off", "none", "reset"]) {
        return Ok(Typed::Command(WaypointCommand::Clear));
    }
    let (first, rest) = line
        .split_once(|c: char| c == ',' || c.is_whitespace())
        .unwrap_or((line, ""));
    let spot = match first.to_ascii_lowercase().as_str() {
        "here" => Some(Spot::Here),
        "target" | "selected" => Some(Spot::Target),
        _ => None,
    };
    if let Some(spot) = spot {
        return Ok(Typed::At {
            spot,
            name: name_from(rest),
        });
    }
    let Some(((ns, ew), rest)) = read_place(line) else {
        return Err(format!("\"{line}\" is not a place. {usage}"));
    };
    if ns.abs() > FURTHEST || ew.abs() > FURTHEST {
        return Err(format!("{} is off the map. {usage}", place_text(ns, ew)));
    }
    Ok(Typed::Command(WaypointCommand::Set {
        ns,
        ew,
        name: name_from(rest),
    }))
}

/// The name in the words after a place, cut to [`LONGEST_NAME`]; `None` when there are none.
fn name_from(rest: &str) -> Option<String> {
    let name = rest
        .trim_start_matches(|c: char| c == ',' || c.is_whitespace())
        .trim();
    (!name.is_empty()).then(|| name.chars().take(LONGEST_NAME).collect())
}

/// A cell and the metres into its landblock, east and north.
pub type CellSpot = (u32, f32, f32);

/// What the game knows of the places a [`Spot`] names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpotFacts {
    /// Where the character stands; `None` out of the world or in portal space.
    pub here: Option<CellSpot>,
    /// Whether the character is in a dungeon.
    pub in_dungeon: bool,
    /// The selected object's name and, when it stands in the world, where; `None` with nothing
    /// selected.
    pub target: Option<(String, Option<CellSpot>)>,
}

/// The waypoint a typed `here` or `target` sets, named `name` (a target is named for itself when
/// no name was typed). `Err` is the one line that says why there is none.
///
/// # Errors
///
/// No place to read: out of the world, in a dungeon, nothing selected or a selection that stands
/// nowhere, or a place off the map.
pub fn at_spot(
    spot: Spot,
    name: Option<String>,
    facts: &SpotFacts,
) -> Result<WaypointCommand, String> {
    if facts.here.is_none() {
        return Err(NOWHERE.to_owned());
    }
    if facts.in_dungeon {
        return Err(IN_DUNGEON.to_owned());
    }
    let (at, name) = match spot {
        Spot::Here => (facts.here, name),
        Spot::Target => {
            let Some((called, at)) = &facts.target else {
                return Err(NOTHING_SELECTED.to_owned());
            };
            let Some(at) = at else {
                return Err(format!("{called} has no place on the map."));
            };
            let name = name.or_else(|| name_from(called));
            (Some(*at), name)
        }
    };
    let (cell, x, y) = at.ok_or_else(|| NOWHERE.to_owned())?;
    let (ns, ew) = place_at(cell, x, y);
    if ns.abs() > FURTHEST || ew.abs() > FURTHEST {
        return Err(format!("{} is off the map.", place_text(ns, ew)));
    }
    Ok(WaypointCommand::Set { ns, ew, name })
}

/// The game's coordinates `(ns, ew)` of `x`, `y` metres into the landblock of `cell`, as the map
/// reads them.
#[must_use]
pub fn place_at(cell: u32, x: f32, y: f32) -> (f64, f64) {
    let unit = |block: u32, m: f32| (f64::from(block) * 192.0 + f64::from(m)) / 240.0 - 101.95;
    let (bx, by) = (cell >> 24, (cell >> 16) & 0xFF);
    (unit(by, y), unit(bx, x))
}

/// The place at the start of `text`, `(ns, ew)`, and what follows it; `None` when it starts with
/// no place. Either half may come first, and a comma or spaces may stand between them.
#[must_use]
pub fn read_place(text: &str) -> Option<((f64, f64), &str)> {
    let (first, rest) = read_half(text)?;
    let rest = rest.trim_start_matches(|c: char| c == ',' || c.is_whitespace());
    let (second, rest) = read_half(rest)?;
    match (first, second) {
        (Half::Ns(ns), Half::Ew(ew)) | (Half::Ew(ew), Half::Ns(ns)) => Some(((ns, ew), rest)),
        _ => None,
    }
}

/// Every place written in `text` as [`read_place`] reads one (`42.3N 33.3E`, `42.3n, 33.3e`,
/// `42 S 33 W`), by the characters it spans. A place stands apart from the words round it, keeps
/// to one line and lies on the map.
#[must_use]
pub fn find_places(text: &str) -> Vec<(std::ops::Range<usize>, (f64, f64))> {
    let mut found = Vec::new();
    let (mut byte, mut at, mut before) = (0, 0, None::<char>);
    while let Some(c) = text[byte..].chars().next() {
        let starts = c.is_ascii_digit() && !before.is_some_and(|b| b.is_alphanumeric() || b == '.');
        if let Some(((ns, ew), rest)) = starts.then(|| read_place(&text[byte..])).flatten() {
            let span = &text[byte..text.len() - rest.len()];
            let apart = !rest.chars().next().is_some_and(char::is_alphanumeric);
            if apart && !span.contains('\n') && ns.abs() <= FURTHEST && ew.abs() <= FURTHEST {
                let n = span.chars().count();
                found.push((at..at + n, (ns, ew)));
                (byte, at, before) = (byte + span.len(), at + n, span.chars().last());
                continue;
            }
        }
        (byte, at, before) = (byte + c.len_utf8(), at + 1, Some(c));
    }
    found
}

/// One half of a place: how far north (south negative) or east (west negative).
#[derive(Debug, Clone, Copy)]
enum Half {
    Ns(f64),
    Ew(f64),
}

/// The half of a place at the start of `text` (`41.6N`, `33.9 W`) and what follows it.
fn read_half(text: &str) -> Option<(Half, &str)> {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let value: f64 = text[..end].parse().ok().filter(|v: &f64| v.is_finite())?;
    let after = text[end..].trim_start();
    let letter = after.chars().next()?;
    let rest = &after[letter.len_utf8()..];
    // The letter ends the half: `33.9East` is no place.
    if rest.chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let half = match letter.to_ascii_uppercase() {
        'N' => Half::Ns(value),
        'S' => Half::Ns(-value),
        'E' => Half::Ew(value),
        'W' => Half::Ew(-value),
        _ => return None,
    };
    Some((half, rest))
}

/// `ns`, `ew` as the game writes a place: `41.6N 33.9E`.
#[must_use]
pub fn place_text(ns: f64, ew: f64) -> String {
    format!(
        "{:.1}{} {:.1}{}",
        ns.abs(),
        if ns >= 0.0 { "N" } else { "S" },
        ew.abs(),
        if ew >= 0.0 { "E" } else { "W" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ns: f64, ew: f64, name: Option<&str>) -> WaypointCommand {
        WaypointCommand::Set {
            ns,
            ew,
            name: name.map(str::to_owned),
        }
    }

    fn way(line: &str) -> Result<WaypointCommand, String> {
        match read(line, false)? {
            Typed::Command(c) => Ok(c),
            other => panic!("{line}: {other:?}"),
        }
    }

    fn at(spot: Spot, name: Option<&str>) -> Typed {
        Typed::At {
            spot,
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn way_reads_a_place_as_the_game_writes_one_in_either_order_with_a_name_after_it() {
        assert_eq!(way(""), Ok(WaypointCommand::Show));
        assert_eq!(way("  CLEAR "), Ok(WaypointCommand::Clear));
        assert_eq!(way("41.6N 33.9E"), Ok(set(41.6, 33.9, None)));
        assert_eq!(way("41.6n, 33.9e"), Ok(set(41.6, 33.9, None)));
        assert_eq!(way("41.6N33.9E"), Ok(set(41.6, 33.9, None)));
        assert_eq!(way("33.9 W 41.6 S"), Ok(set(-41.6, -33.9, None)));
        assert_eq!(
            way("42.1N 33.6E Holtburg lifestone"),
            Ok(set(42.1, 33.6, Some("Holtburg lifestone")))
        );
        assert_eq!(
            way("0N 0E, the middle"),
            Ok(set(0.0, 0.0, Some("the middle")))
        );
        for line in ["Holtburg", "41.6N", "41.6N 33.9N", "41.6North 33.9E", "N E"] {
            let refusal = read(line, false).expect_err(line);
            assert!(refusal.ends_with(USAGE), "{line}: {refusal}");
        }
        let off = read("120N 3E", false).unwrap_err();
        assert!(off.starts_with("120.0N 3.0E is off the map."), "{off}");
        assert_eq!(place_text(-0.04, -33.95), "0.0S 34.0W");
    }

    #[test]
    fn wp_alone_marks_where_the_character_stands_and_way_alone_shows_the_waypoint() {
        assert_eq!(read("", true), Ok(at(Spot::Here, None)));
        assert_eq!(read("   ", true), Ok(at(Spot::Here, None)));
        assert_eq!(read("", false), Ok(Typed::Command(WaypointCommand::Show)));
    }

    #[test]
    fn wp_and_way_read_every_other_form_alike() {
        let cases = [
            ("here", at(Spot::Here, None)),
            ("HERE", at(Spot::Here, None)),
            ("here Mosswart camp", at(Spot::Here, Some("Mosswart camp"))),
            ("here, the camp", at(Spot::Here, Some("the camp"))),
            ("target", at(Spot::Target, None)),
            ("Selected", at(Spot::Target, None)),
            ("target Chief's hut", at(Spot::Target, Some("Chief's hut"))),
            ("show", Typed::Command(WaypointCommand::Show)),
            ("where", Typed::Command(WaypointCommand::Show)),
            ("clear", Typed::Command(WaypointCommand::Clear)),
            ("off", Typed::Command(WaypointCommand::Clear)),
            ("none", Typed::Command(WaypointCommand::Clear)),
            ("Reset", Typed::Command(WaypointCommand::Clear)),
            ("12.3N, 45.6E", Typed::Command(set(12.3, 45.6, None))),
            ("12.3n 45.6w", Typed::Command(set(12.3, -45.6, None))),
            ("45.6E 12.3S", Typed::Command(set(-12.3, 45.6, None))),
            ("12.3N45.6E", Typed::Command(set(12.3, 45.6, None))),
            ("12 N 45 E", Typed::Command(set(12.0, 45.0, None))),
            (
                "12.3N 45.6E Mosswart camp",
                Typed::Command(set(12.3, 45.6, Some("Mosswart camp"))),
            ),
        ];
        for (line, want) in cases {
            assert_eq!(read(line, true), Ok(want.clone()), "@wp {line}");
            assert_eq!(read(line, false), Ok(want), "@way {line}");
        }
    }

    #[test]
    fn a_name_is_cut_to_the_longest_a_waypoint_keeps() {
        let long = "a".repeat(LONGEST_NAME + 5);
        let Ok(Typed::At {
            name: Some(name), ..
        }) = read(&format!("here {long}"), true)
        else {
            panic!("a named here");
        };
        assert_eq!(name.chars().count(), LONGEST_NAME);
    }

    #[test]
    fn wp_refuses_words_that_are_no_place_with_its_own_usage() {
        assert_eq!(
            read("Holtburg", true),
            Err(format!("\"Holtburg\" is not a place. {WP_USAGE}"))
        );
        for line in [
            "41.6N",
            "41.6N 33.9N",
            "33.9E 41.6W",
            "hereabouts",
            "targets",
            "N E",
        ] {
            assert_eq!(
                read(line, true),
                Err(format!("\"{line}\" is not a place. {WP_USAGE}")),
                "{line}"
            );
        }
        assert_eq!(
            read("41.6N 102.5W", true),
            Err(format!("41.6N 102.5W is off the map. {WP_USAGE}"))
        );
    }

    /// Holtburg's landblock, `0xA9B4`, and a spot 84 metres east and 12 north into it: 42.1N 33.6E.
    const HOLTBURG: (u32, f32, f32) = (0xA9B4_0014, 84.0, 12.0);

    fn near(got: &Result<WaypointCommand, String>, ns: f64, ew: f64, name: Option<&str>) {
        let Ok(WaypointCommand::Set {
            ns: n,
            ew: e,
            name: called,
        }) = got
        else {
            panic!("a set waypoint: {got:?}");
        };
        assert!((n - ns).abs() < 1e-9 && (e - ew).abs() < 1e-9, "{n} {e}");
        assert_eq!(called.as_deref(), name);
    }

    #[test]
    fn here_is_where_the_character_stands_to_a_fraction_of_a_metre() {
        let (cell, x, y) = HOLTBURG;
        assert_eq!(
            place_text(place_at(cell, x, y).0, place_at(cell, x, y).1),
            "42.1N 33.6E"
        );
        let facts = SpotFacts {
            here: Some(HOLTBURG),
            ..SpotFacts::default()
        };
        near(&at_spot(Spot::Here, None, &facts), 42.1, 33.6, None);
        near(
            &at_spot(Spot::Here, Some("Home".into()), &facts),
            42.1,
            33.6,
            Some("Home"),
        );
        // A building's room keeps its landblock's metres, so it reads the same.
        let indoors = SpotFacts {
            here: Some((0xA9B4_0105, 84.0, 12.0)),
            ..SpotFacts::default()
        };
        near(&at_spot(Spot::Here, None, &indoors), 42.1, 33.6, None);
    }

    #[test]
    fn target_is_where_the_selection_stands_named_for_it_unless_a_name_is_typed() {
        let facts = SpotFacts {
            here: Some((0xA9B4_0001, 1.0, 1.0)),
            target: Some(("Mosswart Chief".into(), Some((0xA9B4_0014, 84.0, 12.0)))),
            ..SpotFacts::default()
        };
        near(
            &at_spot(Spot::Target, None, &facts),
            42.1,
            33.6,
            Some("Mosswart Chief"),
        );
        near(
            &at_spot(Spot::Target, Some("The chief".into()), &facts),
            42.1,
            33.6,
            Some("The chief"),
        );
    }

    #[test]
    fn here_and_target_say_why_there_is_no_place_to_mark() {
        let nowhere = SpotFacts::default();
        for spot in [Spot::Here, Spot::Target] {
            assert_eq!(at_spot(spot, None, &nowhere), Err(NOWHERE.to_owned()));
        }
        let dungeon = SpotFacts {
            here: Some((0x0174_0105, 10.0, 10.0)),
            in_dungeon: true,
            target: Some(("Drudge".into(), Some((0x0174_0105, 12.0, 10.0)))),
        };
        for spot in [Spot::Here, Spot::Target] {
            assert_eq!(at_spot(spot, None, &dungeon), Err(IN_DUNGEON.to_owned()));
        }
        let outside = SpotFacts {
            here: Some(HOLTBURG),
            ..SpotFacts::default()
        };
        assert_eq!(
            at_spot(Spot::Target, None, &outside),
            Err(NOTHING_SELECTED.to_owned())
        );
        let in_pack = SpotFacts {
            target: Some(("Mana Stone".into(), None)),
            ..outside.clone()
        };
        assert_eq!(
            at_spot(Spot::Target, None, &in_pack),
            Err("Mana Stone has no place on the map.".to_owned())
        );
        let off = SpotFacts {
            here: Some((0xFF00_0001, 191.0, 1.0)),
            ..SpotFacts::default()
        };
        let refusal = at_spot(Spot::Here, None, &off).unwrap_err();
        assert!(refusal.ends_with(" is off the map."), "{refusal}");
    }

    fn places(text: &str) -> Vec<(std::ops::Range<usize>, (f64, f64))> {
        find_places(text)
    }

    #[test]
    fn find_places_reads_the_game_s_own_form() {
        assert_eq!(places("42.3N 33.3E"), [(0..11, (42.3, 33.3))]);
    }

    #[test]
    fn find_places_reads_a_comma_between_the_halves() {
        assert_eq!(places("42.3N, 33.3E"), [(0..12, (42.3, 33.3))]);
    }

    #[test]
    fn find_places_reads_south_and_west() {
        assert_eq!(places("12.5S 40.1W"), [(0..11, (-12.5, -40.1))]);
    }

    #[test]
    fn find_places_reads_whole_numbers() {
        assert_eq!(places("42N 33E"), [(0..7, (42.0, 33.0))]);
    }

    #[test]
    fn find_places_reads_lower_case() {
        assert_eq!(places("42.3n 33.3e"), [(0..11, (42.3, 33.3))]);
    }

    #[test]
    fn find_places_reads_a_space_before_the_letter() {
        assert_eq!(places("42.3 N, 33.3 E"), [(0..14, (42.3, 33.3))]);
    }

    #[test]
    fn find_places_reads_the_halves_in_either_order_and_run_together() {
        assert_eq!(places("33.3E 42.3N"), [(0..11, (42.3, 33.3))]);
        assert_eq!(places("42.3N33.3E"), [(0..10, (42.3, 33.3))]);
    }

    #[test]
    fn find_places_finds_each_place_in_a_note_by_its_characters() {
        let note = "Café at 42.3N, 33.3E. Then 0.5s 7w.";
        assert_eq!(
            places(note),
            [(8..20, (42.3, 33.3)), (27..34, (-0.5, -7.0))]
        );
        assert_eq!(
            note.chars().skip(8).take(12).collect::<String>(),
            "42.3N, 33.3E"
        );
    }

    #[test]
    fn find_places_leaves_plain_numbers_and_half_places() {
        for text in [
            "42.3 33.3",
            "42, 33",
            "Bring 12 of them",
            "42.3N",
            "42.3N 33.3N",
            "33.3E 42.3W",
            "N E",
        ] {
            assert_eq!(places(text), [], "{text}");
        }
    }

    #[test]
    fn find_places_leaves_words_and_places_inside_words() {
        for text in [
            "3 East 2 North",
            "the 2nd and 3rd",
            "x42.3N 33.3E",
            "42.3N 33.3Ex",
            "42.3N 33.3E5",
            "1.2.3N 4E",
        ] {
            assert_eq!(places(text), [], "{text}");
        }
    }

    #[test]
    fn find_places_leaves_a_place_split_over_two_lines_or_off_the_map() {
        assert_eq!(places("42.3N\n33.3E"), []);
        assert_eq!(places("120N 30E"), []);
        assert_eq!(places("42N 102.5W"), []);
    }

    #[test]
    fn way_waypoint_and_wp_are_this_clients_own_commands() {
        use crate::cmd::{CommandHandler, CommandInterp, CommandOutcome, TalkFocus};
        let mut c = CommandInterp::new();
        c.add_turbine_chat_commands();
        for (line, verb, args) in [
            ("/way 41.6N 33.9E", "way", &["41.6N", "33.9E"][..]),
            ("@WAY 41.6N 33.9E", "WAY", &["41.6N", "33.9E"][..]),
            ("/waypoint 41.6N 33.9E", "waypoint", &["41.6N", "33.9E"][..]),
            ("/wp", "wp", &[][..]),
            ("@wp", "wp", &[][..]),
            ("@WP here Camp", "WP", &["here", "Camp"][..]),
            ("/wp target", "wp", &["target"][..]),
            ("/wp 12.3N, 45.6E", "wp", &["12.3N,", "45.6E"][..]),
            ("@wp clear", "wp", &["clear"][..]),
        ] {
            match c.on_chat_command(line, 1, TalkFocus::Say) {
                CommandOutcome::Handled {
                    handler,
                    verb: typed,
                    args: got,
                } => {
                    assert_eq!(handler, CommandHandler::Waypoint, "{line}");
                    assert_eq!(typed, verb, "{line}");
                    assert_eq!(got, args, "{line}");
                }
                other => panic!("{line}: {other:?}"),
            }
        }
        let help = c.do_help(&["way".to_owned()]);
        assert!(
            help.iter().any(|(l, _)| l.contains("@way clear")),
            "{help:?}"
        );
        let help: String = c
            .do_help(&["wp".to_owned()])
            .into_iter()
            .map(|(l, _)| l)
            .collect();
        for form in [
            "@wp -",
            "@wp here",
            "@wp target",
            "@wp <place>",
            "@wp show",
            "@wp clear",
        ] {
            assert!(help.contains(form), "{form}: {help}");
        }
    }
}
