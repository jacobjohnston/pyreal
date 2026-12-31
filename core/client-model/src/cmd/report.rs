//! `@report` and `@perfcapture`, this client's own commands for reporting what it draws and how
//! fast (CD-report-commands). Retail has neither.
//!
//! `@report` prints one line saying where the player stands, where the camera is and how the
//! frame is drawn, and copies it with the objects nearest the player on the lines after it, so a
//! picture seen on one machine can be drawn again on another. About a second later it copies it
//! again with what each part of the frame costs.
//! `@minreport` prints and copies the same line's camera, place, draw distance, window and 3D
//! view alone.
//! `@perfcapture` records the frame times for a while and saves them to a file. Neither sends
//! anything. This module holds the commands' words: what a typed line asks for, and the sentences
//! they answer with.

/// The seconds `@perfcapture` records when it is given none.
pub const DEFAULT_CAPTURE_SECONDS: u32 = 10;

/// The most seconds one capture records.
pub const MAX_CAPTURE_SECONDS: u32 = 60;

/// What `@report` takes: the tail of its refusal.
pub const REPORT_USAGE: &str = "@report takes no words.";

/// What `@minreport` takes: the tail of its refusal.
pub const MIN_REPORT_USAGE: &str = "@minreport takes no words.";

/// What `@perfcapture` takes: the tail of every refusal.
pub const CAPTURE_USAGE: &str =
    "@perfcapture takes a number of seconds from 1 to 60, or none for 10.";

/// The answer when there is no world, and so nothing drawn, yet.
pub const NO_WORLD: &str = "A report can be made once the world is loaded.";

/// The line after the report, once it and the `named` objects nearest the player are on the
/// clipboard, of `within` near enough to name.
#[must_use]
pub fn copied(named: usize, within: usize) -> String {
    match named {
        0 => "The report is on the clipboard.".to_owned(),
        1 => "The report and 1 nearby object are on the clipboard.".to_owned(),
        n if n < within => format!("The report and the {n} nearest objects are on the clipboard."),
        n => format!("The report and {n} nearby objects are on the clipboard."),
    }
}

/// How many parts of the picture the chat names; the report has them all.
const PARTS_NAMED: usize = 5;

/// The line once the report has what its frame costs: the graphics card's and the processor's
/// milliseconds, the percent of full size it is drawn at, and the largest of the `parts`, each
/// with its percent of the graphics card's time.
#[must_use]
pub fn frame_cost(
    graphics: f32,
    processor: f32,
    scale: Option<u32>,
    parts: &[(&str, u32)],
) -> String {
    let drawn = scale.map_or(String::new(), |s| {
        format!(" The world is drawn at {s}% scale.")
    });
    let named: Vec<String> = parts
        .iter()
        .take(PARTS_NAMED)
        .map(|(name, share)| format!("{name} {share}%"))
        .collect();
    format!(
        "A frame here takes the graphics card {graphics:.1} ms and the processor {processor:.1} \
         ms.{drawn} The graphics card's time goes to {}. The report on the clipboard now has \
         the full list.",
        named.join("; ")
    )
}

/// The answer to a capture asked for while one is recording.
pub const ALREADY_RECORDING: &str = "A performance capture is already recording.";

/// Read a typed `@report`'s arguments. `Err` is the one line that says what was wrong.
///
/// # Errors
///
/// Any word at all.
pub fn parse_report(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("Too many words after @report. {REPORT_USAGE}"))
    }
}

/// Read a typed `@minreport`'s arguments. `Err` is the one line that says what was wrong.
///
/// # Errors
///
/// Any word at all.
pub fn parse_min_report(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Too many words after @minreport. {MIN_REPORT_USAGE}"
        ))
    }
}

/// Read a typed `@perfcapture`'s arguments: the seconds to record. `Err` is the one line that
/// says what was wrong.
///
/// # Errors
///
/// More than one word, or a word that is not a whole number of seconds from 1 to
/// [`MAX_CAPTURE_SECONDS`].
pub fn parse_capture(args: &[String]) -> Result<u32, String> {
    let word = match args {
        [] => return Ok(DEFAULT_CAPTURE_SECONDS),
        [word] => word.as_str(),
        _ => {
            return Err(format!(
                "Too many words after @perfcapture. {CAPTURE_USAGE}"
            ))
        }
    };
    match word.parse::<u32>() {
        Ok(seconds) if (1..=MAX_CAPTURE_SECONDS).contains(&seconds) => Ok(seconds),
        _ => Err(format!(
            "\"{word}\" is not a number of seconds. {CAPTURE_USAGE}"
        )),
    }
}

/// The answer to `@perfcapture`, as it starts recording.
#[must_use]
pub fn capture_started(seconds: u32) -> String {
    if seconds == 1 {
        "Recording a performance capture for 1 second.".to_owned()
    } else {
        format!("Recording a performance capture for {seconds} seconds.")
    }
}

/// The answer once a capture is saved: where, what it found, and the seconds the busy code is
/// recorded for next, if it is.
#[must_use]
pub fn capture_saved(path: &str, summary: &str, code: Option<u32>) -> String {
    let mut said = format!("Performance capture saved: {path}\n{summary}");
    if let Some(n) = code {
        let unit = if n == 1 { "second" } else { "seconds" };
        said.push_str(&format!(
            "\nRecording what the game is busy with for {n} more {unit}, in a second file beside \
             it. Stay where you are. The game may run slower until it is done."
        ));
    }
    said
}

/// The answer when a capture could not be saved.
#[must_use]
pub fn capture_failed(why: &str) -> String {
    format!("The performance capture could not be saved: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        crate::cmd::interp::find_all_words(line)
    }

    #[test]
    fn perfcapture_takes_whole_seconds_up_to_a_minute_and_report_takes_nothing() {
        assert_eq!(parse_report(&[]), Ok(()));
        let refused = parse_report(&words("now")).unwrap_err();
        assert!(refused.contains(REPORT_USAGE), "{refused}");
        assert_eq!(parse_min_report(&[]), Ok(()));
        let refused = parse_min_report(&words("now")).unwrap_err();
        assert!(refused.contains(MIN_REPORT_USAGE), "{refused}");

        assert_eq!(parse_capture(&[]), Ok(DEFAULT_CAPTURE_SECONDS));
        for (line, seconds) in [("1", 1), ("30", 30), ("60", 60)] {
            assert_eq!(parse_capture(&words(line)), Ok(seconds), "{line}");
        }
        for line in ["0", "61", "-5", "2.5", "ten", "5 10"] {
            let refused = parse_capture(&words(line)).unwrap_err();
            assert!(refused.contains(CAPTURE_USAGE), "{line}: {refused}");
        }
        assert_eq!(
            capture_started(1),
            "Recording a performance capture for 1 second."
        );
        assert_eq!(
            capture_started(10),
            "Recording a performance capture for 10 seconds."
        );
        assert_eq!(
            capture_saved("a.csv", "3 frames.", None),
            "Performance capture saved: a.csv\n3 frames."
        );
        assert!(capture_saved("a.csv", "3 frames.", Some(1)).contains("for 1 more second,"));
    }

    #[test]
    fn the_copied_sentence_says_how_many_objects_came_with_the_report() {
        assert_eq!(copied(0, 0), "The report is on the clipboard.");
        assert_eq!(
            copied(1, 1),
            "The report and 1 nearby object are on the clipboard."
        );
        assert_eq!(
            copied(12, 12),
            "The report and 12 nearby objects are on the clipboard."
        );
        assert_eq!(
            copied(40, 57),
            "The report and the 40 nearest objects are on the clipboard."
        );
    }

    #[test]
    fn the_frame_cost_sentence_names_the_largest_parts() {
        let parts = [
            ("a", 30),
            ("b", 20),
            ("c", 15),
            ("d", 10),
            ("e", 9),
            ("f", 8),
        ];
        assert_eq!(
            frame_cost(16.84, 5.7, Some(50), &parts),
            "A frame here takes the graphics card 16.8 ms and the processor 5.7 ms. The world is \
             drawn at 50% scale. The graphics card's time goes to a 30%; b 20%; c 15%; d 10%; e \
             9%. The report on the clipboard now has the full list."
        );
    }

    #[test]
    fn help_report_and_help_perfcapture_say_what_each_records_and_ask_for_it_in_reports() {
        let c = crate::cmd::CommandInterp::new();
        for (name, want) in [
            (
                "report",
                "@report - Print a debug line with diagnostic information about where you are (@loc), what you are looking at (camera values), and various client rendering state. Please include this when reporting bugs.\n",
            ),
            (
                "minreport",
                "@minreport - Print a short debug line with only where you are (@loc), what you are looking at (camera values), the draw distance and the size of the window and the 3D view. It is copied to the clipboard, like @report.\n",
            ),
            (
                "/perfcapture",
                "@perfcapture <seconds> - Records performance metrics for <seconds> (default 10) \
                 to a file in your settings folder. Please include this when reporting \
                 performance-related bugs.\n",
            ),
        ] {
            let lines = c.do_help(&[name.to_owned()]);
            assert_eq!(lines.len(), 2, "{name}: {lines:?}");
            assert_eq!(
                lines[1].0,
                format!("{}{want}", crate::cmd::help::FOR_MORE_INFORMATION),
                "{name}"
            );
        }
    }
}
