//! The While You Were Away report, read back from a recorded night's log and crash record, and
//! from the log of an hour the scripted hunt ran with two deaths.

use std::path::PathBuf;
use std::time::Duration;

use pyreal_plugin_api::BotFeature;

use crate::log::{read_lines, LineKind, LogLine};
use crate::report::{clock_words, crash_record, grouped, length_words, parse_spoken, shop_row};
use crate::sample_away::Hunt;
use crate::{AwayReport, AwaySettings, Limits, WallTime};

/// The recorded night: Ethangar's run with a death, stuck spells, loot and two vendor trips,
/// stopped at its 8 hour limit and logged out, and Mira's shop the same night.
fn night() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/away-night")
}

/// What the text rules forbid in a line the player reads.
pub(crate) fn breaks_text_rules(text: &str) -> Option<&'static str> {
    let lower = format!(" {} ", text.to_lowercase());
    if text.contains('\u{2014}') || text.contains('\u{2013}') || text.contains(" - ") {
        return Some("a dash");
    }
    if text.contains(';') {
        return Some("a semicolon");
    }
    for frame in [", not ", " rather than ", " instead of ", " but not "] {
        if lower.contains(frame) {
            return Some("contrast framing");
        }
    }
    for unit in [
        "(m)", "(s)", "(%)", "%", " min ", " mins ", " sec ", " secs ", " hr ", " hrs ", " ms ",
        " xp ", " m.", " s.",
    ] {
        if lower.contains(unit) {
            return Some("a unit for a name");
        }
    }
    None
}

fn texts(r: &AwayReport) -> Vec<String> {
    let mut all = vec![r.headline(), r.hours_line()];
    for (name, lines) in r.rows() {
        all.push(name);
        all.extend(lines);
    }
    all
}

#[test]
fn a_recorded_night_and_its_crash_record_read_back_as_the_report() {
    let r = AwayReport::from_files(&night(), "Ethangar").expect("a run in the log");
    assert_eq!(clock_words(r.began), "10:20 PM");
    assert_eq!(clock_words(r.ended), "6:12 AM");
    assert_eq!(r.lasted(), Duration::from_secs(7 * 3600 + 52 * 60));
    assert_eq!(r.place.as_deref(), Some("around 42.3N 33.5E"));
    assert_eq!(r.experience, 48_210_000);
    assert_eq!(r.kills, 1_284);
    assert_eq!(
        r.by_hour,
        [5_600_000, 7_200_000, 6_900_000, 8_100_000, 3_600_000, 7_900_000, 7_500_000, 1_410_000]
    );
    assert_eq!(r.by_hour.iter().sum::<u64>(), r.experience);
    assert_eq!(r.deaths.len(), 1);
    let d = &r.deaths[0];
    assert_eq!(clock_words(d.at), "2:31 AM");
    assert_eq!(d.killer.as_deref(), Some("a Sclavus Bandit"));
    assert_eq!(d.vitae, Some(5));
    assert!(d.back);
    assert_eq!(
        d.corpse.as_deref(),
        Some("Took 12 items back from the corpse.")
    );
    assert_eq!((r.stuck, r.stuck_for), (4, Duration::from_secs(180)));
    assert_eq!(r.kept, 27);
    assert_eq!((r.sold, r.sold_for, r.trips), (140, 212_400, 2));
    assert_eq!(
        r.components,
        [
            ("Lead Scarabs".to_owned(), 40),
            ("Prismatic Tapers".to_owned(), 120)
        ]
    );
    assert_eq!(r.buffed, None, "Buff Others did not run");
    assert_eq!(r.shops.len(), 1);
    let s = &r.shops[0];
    assert_eq!(
        (s.character.as_str(), s.items, s.takings, s.restarted),
        ("Mira", 23, 34_600, 3),
        "the sale before the run is not counted"
    );
    assert_eq!(
        r.stop.as_deref(),
        Some("Automation stopped because it reached your limit of 8 hours.")
    );
    assert_eq!(r.logged_out.map(clock_words).as_deref(), Some("6:17 AM"));
    assert_eq!(
        r.last_decision.as_deref(),
        Some("Auto-Combat: attacking Sclavus Bandit high at 85 percent."),
        "from the crash record"
    );

    // The wording.
    assert_eq!(
        r.headline(),
        "Auto-Combat ran for 7 hours 52 minutes around 42.3N 33.5E and stopped at 6:12 AM because it reached your limit of 8 hours. It logged out at 6:17 AM."
    );
    assert_eq!(
        r.hours_line(),
        "Experience each hour. The fifth hour was slow after a death."
    );
    let rows = r.rows();
    let row = |name: &str| {
        rows.iter()
            .find(|(n, _)| n == name)
            .map(|(_, l)| l.join(" "))
            .unwrap_or_else(|| panic!("no {name} row: {rows:#?}"))
    };
    assert_eq!(row("Experience"), "48,210,000");
    assert_eq!(row("Kills"), "1,284");
    assert_eq!(
        row("Deaths"),
        "At 2:31 AM to a Sclavus Bandit, with 5 percent vitae after. Took 12 items back from the corpse. It went back to hunting."
    );
    assert_eq!(
        row("Stuck"),
        "4 times, 3 minutes in all. It got going again each time."
    );
    assert_eq!(row("Kept"), "27 items.");
    assert_eq!(row("Sold"), "140 items for 212,400 pyreals on 2 trips.");
    assert_eq!(row("Components"), "Lead Scarabs 40, Prismatic Tapers 120.");
    assert_eq!(
        row("Shop"),
        "Mira sold 23 items for 34,600 pyreals. 3 trades started over after an offer changed."
    );
    assert_eq!(
        row("Before it stopped"),
        "Auto-Combat: attacking Sclavus Bandit high at 85 percent."
    );
    assert!(rows.iter().all(|(n, _)| n != "Buff Others"));
    for t in texts(&r) {
        assert_eq!(breaks_text_rules(&t), None, "{t}");
    }
}

#[test]
fn the_crash_record_gives_the_stop_when_the_log_ends_while_it_ran() {
    let path = night().join("automation/Ethangar.log");
    let all = read_lines(&path).unwrap();
    let cut = all
        .iter()
        .position(|l| l.kind == LineKind::Stop && l.text.starts_with("Automation stopped"))
        .unwrap();
    let lines = &all[..cut];
    let crash = crash_record(
        &std::fs::read_to_string(night().join("automation/Ethangar.last-stop.txt")).unwrap(),
    );
    let r = AwayReport::read(lines, Some(&crash)).unwrap();
    assert_eq!(r.why().as_deref(), Some("it reached your limit of 8 hours"));
    assert_eq!(clock_words(r.ended), "6:12 AM");
    // Without the crash record the report says the log ends while it ran.
    let r = AwayReport::read(lines, None).unwrap();
    assert_eq!(r.stop, None);
    assert_eq!(
        r.headline(),
        "Auto-Combat ran for 7 hours 51 minutes around 42.3N 33.5E. The log ends at 6:11 AM while it was still running."
    );
    // A crash record from an earlier run is not this run's.
    let mut old = crash.clone();
    if let Some(s) = &mut old.stop {
        s.at.unix_ms = 0;
    }
    let r = AwayReport::read(lines, Some(&old)).unwrap();
    assert_eq!(r.stop, None);
    assert_eq!(r.last_decision, None);
}

#[test]
fn a_run_the_player_stopped_says_so_and_has_no_step_before_it() {
    let path = night().join("automation/Ethangar.log");
    let all = read_lines(&path).unwrap();
    // The first run in the file, read alone: three kills, stopped by the player.
    let r = AwayReport::read(&all[..3], None).unwrap();
    assert_eq!(r.why().as_deref(), Some("you stopped it"));
    assert_eq!(r.kills, 3);
    assert_eq!(r.last_decision, None);
    assert_eq!(
        r.headline(),
        "Auto-Combat ran for 2 minutes and stopped at 7:02 PM because you stopped it."
    );
    let rows = r.rows();
    assert!(rows.iter().any(|(n, l)| n == "Deaths" && l == &["None."]));
    assert!(rows.iter().any(|(n, l)| n == "Stuck" && l == &["Never."]));
    assert!(rows.iter().all(|(n, _)| n != "Sold" && n != "Components"));
    // No run at all.
    assert_eq!(AwayReport::read(&all[3..5], None), None);
}

#[test]
fn buff_others_and_a_shop_add_their_rows_when_they_ran() {
    let at = |s: u64| WallTime {
        unix_ms: 1_796_040_000_000 + s * 1000,
        utc_offset_secs: 0,
    };
    let l = |s: u64, kind: LineKind, text: &str| LogLine::new(at(s), kind, text);
    let lines = vec![
        l(
            0,
            LineKind::Note,
            "Keep Hunting While I Am Away was turned on.",
        ),
        l(60, LineKind::Note, "Buff Others: Buffed Alba: 12 buffs."),
        l(
            120,
            LineKind::Note,
            "Buff Others: Buffed Kaelis: 9 of 12 buffs. Not cast: Fealty Self.",
        ),
        l(
            180,
            LineKind::Note,
            "Buff Others: Buffing Borin: Melee, 12 buffs.",
        ),
        l(240, LineKind::Note, "Buff Others: Buffed Borin: 12 buffs."),
        l(3600, LineKind::Stop, "Stopped by you."),
    ];
    let r = AwayReport::read(&lines, None).unwrap();
    assert_eq!(r.buffed, Some((3, 33)));
    let rows = r.rows();
    assert!(rows
        .iter()
        .any(|(n, l)| n == "Buff Others" && l == &["Buffed 3 players with 33 buffs."]));
    let shop = vec![
        l(
            10,
            LineKind::Note,
            "Shop: Sold 1 item to Kaelis for 1,200 pyreals.",
        ),
        l(
            20,
            LineKind::Note,
            "Shop: A trade with Kaelis started over because the offer changed.",
        ),
        l(
            9000,
            LineKind::Note,
            "Shop: Sold 4 items to Borin for 800 pyreals.",
        ),
    ];
    let row = shop_row("Mira", &shop, at(0), at(3600)).unwrap();
    assert_eq!((row.items, row.takings, row.restarted), (1, 1_200, 1));
    assert_eq!(shop_row("Mira", &shop[2..], at(0), at(3600)), None);
}

#[test]
fn spoken_times_numbers_and_clock_words_read_back() {
    assert_eq!(parse_spoken("a minute"), Some(Duration::from_secs(60)));
    assert_eq!(parse_spoken("an hour"), Some(Duration::from_secs(3600)));
    assert_eq!(parse_spoken("10 minutes"), Some(Duration::from_secs(600)));
    assert_eq!(parse_spoken("45 seconds"), Some(Duration::from_secs(45)));
    assert_eq!(parse_spoken("a while"), None);
    for d in [1, 45, 60, 600, 3600, 7200] {
        let d = Duration::from_secs(d);
        assert_eq!(parse_spoken(&crate::watchdog::spoken(d)), Some(d));
    }
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(1_000), "1,000");
    assert_eq!(grouped(48_210_000), "48,210,000");
    let at = |h: u64, m: u64, off: i32| WallTime {
        unix_ms: (h * 3600 + m * 60) * 1000,
        utc_offset_secs: off,
    };
    assert_eq!(clock_words(at(0, 5, 0)), "12:05 AM");
    assert_eq!(clock_words(at(12, 0, 0)), "12:00 PM");
    assert_eq!(clock_words(at(14, 12, -8 * 3600)), "6:12 AM");
    assert_eq!(length_words(Duration::from_secs(30)), "under a minute");
    assert_eq!(length_words(Duration::from_secs(3600)), "an hour");
    assert_eq!(length_words(Duration::from_secs(3660)), "1 hour 1 minute");
    assert_eq!(
        length_words(Duration::from_secs(7 * 3600 + 52 * 60)),
        "7 hours 52 minutes"
    );
}

/// The last tally, stamped a few milliseconds after the stop line, still counts in the last hour.
#[test]
fn the_tally_written_just_after_the_stop_counts_in_the_last_hour() {
    let mut h = Hunt::new(AwaySettings::default());
    h.switch(BotFeature::CombatUnattended, true).unwrap();
    h.fight.engine.set_limits(Limits {
        session: Some(Duration::from_secs(600)),
        ..Limits::default()
    });
    h.run_for(11.0 * 60.0);
    assert!(!h.fight.engine.any_on(), "stopped at its limit");
    let mut lines: Vec<LogLine> = h.fight.engine.log().lines().cloned().collect();
    let stop = lines
        .iter()
        .rposition(|l| l.kind == LineKind::Stop)
        .expect("a stop line");
    let tally = stop
        + 1
        + lines[stop + 1..]
            .iter()
            .position(|l| l.text.contains(" kills, "))
            .expect("the last tally after the stop");
    lines[tally].at.unix_ms = lines[stop].at.unix_ms + 5;
    let r = AwayReport::read(&lines, None).unwrap();
    assert!(r.experience > 0, "{r:?}");
    assert_eq!(r.by_hour, [r.experience]);
}

/// The scripted hunt runs an hour on a fake clock with two deaths and stops at the player's
/// limit; the report read from its log says the same as the hunt.
#[test]
fn an_unattended_hour_with_two_deaths_reads_back_as_its_report() {
    let mut h = Hunt::new(AwaySettings::default());
    h.switch(BotFeature::SelfBuff, true).unwrap();
    h.switch(BotFeature::CombatUnattended, true).unwrap();
    h.fight.engine.set_limits(Limits {
        session: Some(Duration::from_secs(3600)),
        ..Limits::default()
    });
    h.run_for(20.0 * 60.0);
    h.die("Drudge Skulker");
    h.run_for(25.0 * 60.0);
    h.die("Drudge Slinker");
    h.run_for(16.0 * 60.0);
    assert!(!h.fight.engine.any_on(), "stopped at the hour");
    let lines: Vec<LogLine> = h.fight.engine.log().lines().cloned().collect();
    let r = AwayReport::read(&lines, Some(h.fight.engine.log().crash_record())).unwrap();
    assert!(
        r.lasted().abs_diff(Duration::from_secs(3600)) < Duration::from_secs(1),
        "{:?}",
        r.lasted()
    );
    assert_eq!(r.kills, h.away.kills());
    assert_eq!(r.experience, h.fight.world.obs.experience);
    assert_eq!(r.by_hour, [r.experience]);
    assert_eq!(r.deaths.len(), 2);
    assert_eq!(r.deaths[0].killer.as_deref(), Some("a Drudge Skulker"));
    assert_eq!(r.deaths[1].killer.as_deref(), Some("a Drudge Slinker"));
    assert_eq!(r.deaths[0].vitae, Some(5));
    assert_eq!(r.deaths[1].vitae, Some(10));
    assert!(r.deaths.iter().all(|d| d.back));
    assert_eq!(
        r.deaths[0].corpse.as_deref(),
        Some("Took 3 items back from the corpse.")
    );
    assert_eq!(r.why().as_deref(), Some("it reached your limit of an hour"));
    assert!(r.last_decision.is_some());
    assert!(r.kills > 100, "{}", r.kills);
    for t in texts(&r) {
        assert_eq!(breaks_text_rules(&t), None, "{t}");
    }
}

/// What reading the report costs over a log file at its cap: a full night's run written out to
/// 1 MiB (about 9,000 lines) and the file moved aside before it, read and summed.
#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_the_report_over_a_full_log() {
    use crate::log::{log_path, LogFile, FILE_CAP_BYTES};
    use std::time::Instant;
    let dir = std::env::temp_dir().join(format!("pyreal-report-timing-{}", std::process::id()));
    let path = log_path(&dir, "Ethangar");
    let mut file = LogFile::open(path.clone(), FILE_CAP_BYTES).unwrap();
    let night = read_lines(&night().join("automation/Ethangar.log")).unwrap();
    let mut written = 0_u64;
    let mut n = 0;
    // The night, its busy middle repeated with decisions until the file is at its cap.
    for l in &night[..night.len() / 2] {
        file.write(l).unwrap();
    }
    while written < FILE_CAP_BYTES - 4096 {
        let l = LogLine::new(
            night[night.len() / 2].at,
            LineKind::Decision,
            "Auto-Combat: attacking Sclavus Bandit high at 85 percent.",
        );
        file.write(&l).unwrap();
        written += l.to_line().len() as u64 + 1;
        n += 1;
    }
    for l in &night[night.len() / 2..] {
        file.write(l).unwrap();
    }
    let mut times = Vec::new();
    let mut r = None;
    for _ in 0..20 {
        let t = Instant::now();
        r = AwayReport::from_files(&dir, "Ethangar");
        times.push(t.elapsed());
    }
    times.sort();
    let r = r.expect("a run");
    println!(
        "the report over {} lines ({} filler): median {:.2} ms, slowest {:.2} ms",
        n + night.len(),
        n,
        times[times.len() / 2].as_secs_f64() * 1e3,
        times[times.len() - 1].as_secs_f64() * 1e3
    );
    assert_eq!(r.kills, 1_284);
    let _ = std::fs::remove_dir_all(&dir);
}
