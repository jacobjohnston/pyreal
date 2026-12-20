//! The log's lines, the per-character file and the crash record.

use std::path::PathBuf;

use pyreal_plugin_api::{BotFeature, BotRule};

use super::{action, Rig, TestActivity, START_MS};
use crate::clock::{format_wall, parse_wall};
use crate::log::{crash_path, file_stem, log_path, read_lines, CRASH_DECISIONS};
use crate::{ActionKind, LineKind, Log, LogFile, LogLine, Priority, Settings, WallTime};

/// A fresh folder under the system's temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let p =
            std::env::temp_dir().join(format!("pyreal-automation-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_decision_refusal_and_stop_is_one_timed_line() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.world
        .set_policy(&[(BotFeature::Combat, BotRule::Deny)], &[]);
    let _ = r.on(BotFeature::Combat);
    r.on(BotFeature::SelfBuff).unwrap();
    r.after(2.0);
    r.auto.panic(&mut r.world);
    let lines: Vec<(u64, LineKind, String)> = r
        .auto
        .log()
        .lines()
        .map(|l| (l.at.unix_ms - START_MS, l.kind, l.text.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                0,
                LineKind::Refusal,
                "Auto-Combat was not turned on. This server does not allow Auto-Combat.".into()
            ),
            (
                0,
                LineKind::Note,
                "Auto-Buff was turned on, with Auto-Heal.".into()
            ),
            (
                2000,
                LineKind::Decision,
                "Chose buff: Strength Self runs out soon".into()
            ),
            (
                2000,
                LineKind::Decision,
                "buff: casting Strength Self.".into()
            ),
            (
                2000,
                LineKind::Stop,
                "Stopped by the panic key. Peace mode was asked for.".into()
            ),
        ]
    );
    assert!(r.auto.log().lines().all(|l| !l.to_line().contains('\n')));
}

#[test]
fn log_text_with_tabs_and_line_breaks_stays_one_line() {
    let l = LogLine::new(WallTime::default(), LineKind::Note, "a\tb\nc\rd");
    assert_eq!(l.text, "a b c d");
    assert_eq!(LogLine::parse(&l.to_line()), Some(l));
}

#[test]
fn the_crash_record_holds_exactly_the_last_200_decisions() {
    let mut log = Log::in_memory();
    let at = WallTime::default();
    for i in 0..450 {
        log.push(LogLine::new(
            at,
            LineKind::Decision,
            &format!("decision {i}"),
        ));
        log.push(LogLine::new(at, LineKind::Note, &format!("note {i}")));
    }
    log.push(LogLine::new(
        at,
        LineKind::Stop,
        "Automation stopped because you were disconnected.",
    ));
    let c = log.crash_record();
    assert_eq!(c.decisions.len(), CRASH_DECISIONS);
    assert_eq!(CRASH_DECISIONS, 200);
    assert_eq!(c.decisions.front().unwrap().text, "decision 250");
    assert_eq!(c.decisions.back().unwrap().text, "decision 449");
    assert!(c.decisions.iter().all(|l| l.kind == LineKind::Decision));
    assert_eq!(
        c.stop.as_ref().unwrap().text,
        "Automation stopped because you were disconnected."
    );
    let text = c.to_text();
    assert_eq!(text.lines().count(), 201);
    assert!(text
        .lines()
        .next()
        .unwrap()
        .ends_with("stop\tAutomation stopped because you were disconnected."));
    // Fewer than 200: all of them.
    let mut log = Log::in_memory();
    for i in 0..199 {
        log.push(LogLine::new(at, LineKind::Decision, &format!("d{i}")));
    }
    assert_eq!(log.crash_record().decisions.len(), 199);
}

#[test]
fn log_lines_round_trip_through_the_file() {
    let dir = TempDir::new("round-trip");
    let mut log = Log::for_character(&dir.0, "Ethangar");
    assert_eq!(
        log.file_path(),
        Some(log_path(&dir.0, "Ethangar").as_path())
    );
    let lines: Vec<LogLine> = (0..50u64)
        .map(|i| {
            LogLine::new(
                WallTime {
                    unix_ms: START_MS + i * 1234,
                    utc_offset_secs: -5 * 3600,
                },
                [
                    LineKind::Decision,
                    LineKind::Refusal,
                    LineKind::Stop,
                    LineKind::Note,
                ][(i % 4) as usize],
                &format!("line {i}: Auto-Buff, Strength Self."),
            )
        })
        .collect();
    for l in &lines {
        log.push(l.clone());
    }
    drop(log);
    assert_eq!(read_lines(&log_path(&dir.0, "Ethangar")).unwrap(), lines);
    // A second session adds to the same file.
    let mut log = Log::for_character(&dir.0, "Ethangar");
    log.push(lines[0].clone());
    assert_eq!(read_lines(&log_path(&dir.0, "Ethangar")).unwrap().len(), 51);
    assert_eq!(log.lines().len(), 1, "the session keeps its own lines");
}

#[test]
fn the_log_file_moves_aside_at_its_cap() {
    let dir = TempDir::new("rotation");
    let path = dir.0.join("automation").join("Rotor.log");
    let mut file = LogFile::open(path.clone(), 1000).unwrap();
    let line = LogLine::new(
        WallTime {
            unix_ms: START_MS,
            utc_offset_secs: 0,
        },
        LineKind::Decision,
        &"x".repeat(60),
    );
    let per = line.to_line().len() as u64 + 1;
    let fit = 1000 / per;
    for _ in 0..fit {
        file.write(&line).unwrap();
    }
    assert!(!file.rotated_path().exists());
    file.write(&line).unwrap();
    assert!(file.rotated_path().exists());
    assert_eq!(
        file.rotated_path(),
        dir.0.join("automation").join("Rotor.1.log")
    );
    assert_eq!(read_lines(&file.rotated_path()).unwrap().len() as u64, fit);
    assert_eq!(read_lines(&path).unwrap().len(), 1);
    // Filling it again replaces the old one: one old file at most.
    for _ in 0..fit {
        file.write(&line).unwrap();
    }
    assert_eq!(read_lines(&file.rotated_path()).unwrap().len() as u64, fit);
    assert!(std::fs::metadata(&path).unwrap().len() <= 1000);
    let files = std::fs::read_dir(dir.0.join("automation")).unwrap().count();
    assert_eq!(files, 2);
}

#[test]
fn a_hard_stop_writes_the_crash_record_file() {
    let dir = TempDir::new("crash");
    let mut r = Rig::with(Settings::default(), Log::for_character(&dir.0, "Ethangar"));
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff)),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    for _ in 0..5 {
        r.after(1.0);
        r.world.answer_last(Ok(()));
    }
    r.world.obs.connected = false;
    r.after(1.0);
    let text = std::fs::read_to_string(crash_path(&dir.0, "Ethangar")).unwrap();
    let lines: Vec<LogLine> = text.lines().filter_map(LogLine::parse).collect();
    assert_eq!(lines[0].kind, LineKind::Stop);
    assert_eq!(
        lines[0].text,
        "Automation stopped because you were disconnected."
    );
    assert!(lines[1..].iter().all(|l| l.kind == LineKind::Decision));
    assert_eq!(
        lines.len(),
        1 + 1 + 5,
        "the stop, the choice and five casts"
    );
    // The player's own stop leaves the last record alone.
    std::fs::remove_file(crash_path(&dir.0, "Ethangar")).unwrap();
    r.world.obs.connected = true;
    r.on(BotFeature::SelfBuff).unwrap();
    r.after(1.0);
    r.auto.stop_all(&mut r.world);
    assert!(!crash_path(&dir.0, "Ethangar").exists());
    // And the log file has every line of the session.
    let logged = read_lines(&log_path(&dir.0, "Ethangar")).unwrap();
    assert_eq!(logged.len(), r.auto.log().lines().len());
}

#[test]
fn a_log_file_that_will_not_open_leaves_the_log_in_memory() {
    let dir = TempDir::new("no-file");
    // A file where the folder should be.
    std::fs::write(dir.0.join("automation"), b"in the way").unwrap();
    let mut log = Log::for_character(&dir.0, "Ethangar");
    assert!(log.file_error().is_some());
    assert_eq!(log.file_path(), None);
    log.push(LogLine::new(WallTime::default(), LineKind::Note, "kept"));
    assert_eq!(log.lines().len(), 1);
    let mut r = Rig::with(Settings::default(), log);
    r.tick();
    assert!(r.auto.status().log_file_error.is_some());
}

#[test]
fn a_characters_name_becomes_a_safe_file_name() {
    for (name, stem) in [
        ("Ethangar", "Ethangar"),
        ("Sir Ethangar", "Sir Ethangar"),
        ("O'Brien-Smith", "O'Brien-Smith"),
        ("../../etc/passwd", "______etc_passwd"),
        ("a/b\\c:d", "a_b_c_d"),
        ("", "_"),
        ("..", "__"),
        (".hidden", "_hidden"),
        ("+Ethangar", "_Ethangar"),
    ] {
        assert_eq!(file_stem(name), stem, "{name:?}");
        let p = log_path(std::path::Path::new("/settings"), name);
        assert_eq!(
            p.parent(),
            Some(std::path::Path::new("/settings/automation")),
            "{name:?}"
        );
    }
}

#[test]
fn wall_times_format_and_parse_back() {
    let fixed = [
        (START_MS, 0, "2026-11-30 12:00:00.000 +00:00"),
        (START_MS + 1, 3600, "2026-11-30 13:00:00.001 +01:00"),
        (START_MS, -5 * 3600 - 1800, "2026-11-30 06:30:00.000 -05:30"),
        (0, 0, "1970-01-01 00:00:00.000 +00:00"),
        (951_782_400_000, 0, "2000-02-29 00:00:00.000 +00:00"),
        (1_704_067_199_999, 0, "2023-12-31 23:59:59.999 +00:00"),
        (1_704_067_200_000, -60, "2023-12-31 23:59:00.000 -00:01"),
    ];
    for (ms, off, text) in fixed {
        let t = WallTime {
            unix_ms: ms,
            utc_offset_secs: off,
        };
        assert_eq!(format_wall(t), text);
        assert_eq!(parse_wall(text), Some(t), "{text}");
    }
    // Many times across two centuries and every offset in half hours.
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let ms = x % 6_000_000_000_000;
        let off = i32::try_from(x % 53).unwrap() * 1800 - 12 * 3600;
        let t = WallTime {
            unix_ms: ms + 43_200_000,
            utc_offset_secs: off,
        };
        assert_eq!(parse_wall(&format_wall(t)), Some(t), "{t:?}");
    }
    for bad in [
        "",
        "2026-13-01 00:00:00.000 +00:00",
        "2026-11-30 12:00:00 +00:00",
        "x y z",
    ] {
        assert_eq!(parse_wall(bad), None, "{bad:?}");
    }
}

#[test]
fn a_traced_category_writes_its_lines_to_its_own_file_and_the_chat() {
    use crate::log::trace_dir;
    use pyreal_plugin_api::{LogCat, TraceLevel, TraceLevels};
    let dir = TempDir::new("trace");
    let mut log = Log::for_character(&dir.0, "Ethangar");
    let at = WallTime {
        unix_ms: START_MS,
        utc_offset_secs: 0,
    };
    let line = |cat, text: &str| LogLine::new(at, LineKind::Note, text).in_cat(cat);
    // Nothing traced: the lines go to the log alone, and a trace line nowhere.
    log.push(line(LogCat::Combat, "Auto-Combat: attacking"));
    log.trace(line(LogCat::Doors, "door 70000001: targeted"));
    assert_eq!(log.lines().len(), 1);
    assert!(!trace_dir(&dir.0, "Ethangar").exists());
    let mut levels = TraceLevels::default();
    levels.set(LogCat::Combat, TraceLevel::Trace);
    levels.set(LogCat::Doors, TraceLevel::Info);
    log.set_tracing(levels, true);
    log.push(line(LogCat::Combat, "Auto-Combat: attacking again"));
    log.push(line(LogCat::Looting, "Auto-Loot: looting"));
    log.trace(line(LogCat::Combat, "a trace line kept for its file"));
    log.trace(line(LogCat::Doors, "door 70000001: opened"));
    let combat = read_lines(&log.trace_path(LogCat::Combat, at).unwrap()).unwrap();
    let texts: Vec<&str> = combat.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Auto-Combat: attacking again",
            "a trace line kept for its file"
        ]
    );
    assert!(log
        .trace_path(LogCat::Combat, at)
        .unwrap()
        .ends_with(format!("Combat_{}.txt", &format_wall(at)[..10])));
    assert!(!log.trace_path(LogCat::Looting, at).unwrap().exists());
    // At Info a trace line is the log's too, as routine detail; at Trace it is not.
    let kept: Vec<(&str, bool)> = log.lines().map(|l| (l.text.as_str(), l.routine)).collect();
    assert_eq!(
        kept,
        [
            ("Auto-Combat: attacking", false),
            ("Auto-Combat: attacking again", false),
            ("Auto-Loot: looting", false),
            ("door 70000001: opened", true),
        ]
    );
    let chat: Vec<String> = log.take_chat().into_iter().map(|l| l.text).collect();
    assert_eq!(
        chat,
        [
            "Auto-Combat: attacking again",
            "a trace line kept for its file",
            "door 70000001: opened",
        ]
    );
    assert!(log.take_chat().is_empty());
    // Debug to chat off keeps nothing for the chat.
    log.set_tracing(levels, false);
    log.push(line(LogCat::Combat, "Auto-Combat: once more"));
    assert!(log.take_chat().is_empty());
}

#[test]
fn an_activitys_lines_carry_its_category() {
    let mut r = Rig::new();
    r.add(
        TestActivity::new("buff", Priority::Buffs, Some(BotFeature::SelfBuff))
            .in_cat(pyreal_plugin_api::LogCat::Buffing),
        Some("Strength Self runs out soon"),
        Some(action(ActionKind::Cast, "casting Strength Self")),
    );
    r.on(BotFeature::SelfBuff).unwrap();
    r.after(2.0);
    let cats: Vec<(pyreal_plugin_api::LogCat, String)> = r
        .auto
        .log()
        .lines()
        .map(|l| (l.cat, l.text.clone()))
        .collect();
    assert!(
        cats.iter()
            .any(|(c, t)| *c == pyreal_plugin_api::LogCat::Buffing
                && t.contains("casting Strength Self")),
        "{cats:#?}"
    );
    assert!(
        cats.iter()
            .any(|(c, t)| *c == pyreal_plugin_api::LogCat::General && t.contains("was turned on")),
        "{cats:#?}"
    );
}
