//! The While You Were Away report: what one run of Keep Hunting While I Am Away did, read back from
//! the character's log and the crash record. Time, experience by hour, kills, each death and
//! stuck spell, loot kept and sold, components used, the rows of Buff Others and of a shop on any
//! of the player's characters when they ran, and why it stopped.
//!
//! The log is the record: every number here comes from a line some activity wrote ([`crate::away`]'s
//! tally, Auto-Loot's, Auto-Sell's, Buff Others', the watchdog's), so the report of a run is the
//! same whether it is read the moment the run stops or after the client starts again.

use std::path::Path;
use std::time::Duration;

use crate::away::{CORPSE, HUNTING, NAME, RECOVERY, SO_FAR, USED_SO_FAR};
use crate::clock::WallTime;
use crate::log::{read_lines, CrashRecord, LineKind, LogLine};

/// The line that begins a run.
fn began_line() -> String {
    format!("{NAME} was turned on.")
}

/// A death, as the report shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeathRow {
    pub at: WallTime,
    /// "to a Drudge Skulker".
    pub killer: Option<String>,
    pub vitae: Option<u32>,
    /// It got back to where the hunt began.
    pub back: bool,
    /// What happened to the corpse, as the log says it.
    pub corpse: Option<String>,
}

/// A shop's night, on one of the player's characters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShopRow {
    pub character: String,
    pub items: u32,
    pub takings: u64,
    /// Trades that started over after an offer changed.
    pub restarted: u32,
}

/// One run of Keep Hunting While I Am Away.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AwayReport {
    pub began: WallTime,
    pub ended: WallTime,
    /// "around 41.2N 33.6E" or "indoors".
    pub place: Option<String>,
    pub experience: u64,
    pub luminance: u64,
    pub kills: u32,
    /// Experience earned in each hour of the run, the last one partly.
    pub by_hour: Vec<u64>,
    pub deaths: Vec<DeathRow>,
    /// The watchdog's steps when something made no progress, and the time it was stuck.
    pub stuck: u32,
    pub stuck_for: Duration,
    pub kept: u32,
    pub sold: u32,
    pub sold_for: u64,
    pub trips: u32,
    /// Components used, by name.
    pub components: Vec<(String, u32)>,
    /// Buff Others: players buffed and buffs cast, when it ran.
    pub buffed: Option<(u32, u32)>,
    pub shops: Vec<ShopRow>,
    /// The line the run ended with; `None` when the log ends while it ran.
    pub stop: Option<String>,
    pub logged_out: Option<WallTime>,
    /// The last decision before a stop the player didn't ask for, from the crash record.
    pub last_decision: Option<String>,
}

/// The number a line holds after `prefix`, commas allowed.
fn number_after(text: &str, prefix: &str) -> Option<u64> {
    let rest = text.split_once(prefix)?.1;
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The first number in `text`, commas allowed.
fn first_number(text: &str) -> Option<u64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    number_after(&text[start..], "")
}

/// A spoken length of time back as a duration: "a minute", "10 minutes", "45 seconds".
#[must_use]
pub fn parse_spoken(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (n, unit) = match s.split_once(' ')? {
        ("a" | "an", u) => (1, u),
        (n, u) => (n.parse::<u64>().ok()?, u),
    };
    let secs = match unit.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 3600,
        _ => return None,
    };
    Some(Duration::from_secs(n * secs))
}

/// A number with commas between its thousands.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The time of day a wall time shows in its own zone: "6:12 AM".
#[must_use]
pub fn clock_words(t: WallTime) -> String {
    let local = i64::try_from(t.unix_ms / 1000).unwrap_or(0) + i64::from(t.utc_offset_secs);
    let mins = local.rem_euclid(86_400) / 60;
    let (h, m) = (mins / 60, mins % 60);
    let (h12, half) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{m:02} {half}")
}

/// A length of time in hours and minutes: "7 hours 52 minutes", "an hour", "under a minute".
#[must_use]
pub fn length_words(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    let (h, m) = (mins / 60, mins % 60);
    let hours = match h {
        0 => None,
        1 => Some("an hour".to_owned()),
        n => Some(format!("{n} hours")),
    };
    let minutes = match m {
        0 => None,
        1 => Some("1 minute".to_owned()),
        n => Some(format!("{n} minutes")),
    };
    match (hours, minutes) {
        (None, None) => "under a minute".to_owned(),
        (Some(h), None) => h,
        (None, Some(m)) => m,
        (Some(h), Some(m)) => format!("{} {m}", h.replace("an hour", "1 hour")),
    }
}

/// Whether a line ends the run that began at the last turn on.
fn ends_run(l: &LogLine) -> bool {
    let t = l.text.as_str();
    match l.kind {
        LineKind::Stop => {
            t.starts_with("Stopped by") || t.starts_with("Automation stopped because")
        }
        LineKind::Note => t == format!("{NAME} was turned off."),
        LineKind::Refusal => {
            t.contains(&format!("{NAME} has stopped")) || t.contains(&format!("allows {NAME}. It"))
        }
        LineKind::Decision => false,
    }
}

impl AwayReport {
    /// The last run in `lines` (oldest first), with the crash record written at its stop, if
    /// any; `None` when no run of Keep Hunting is in them.
    #[must_use]
    pub fn read(lines: &[LogLine], crash: Option<&CrashRecord>) -> Option<Self> {
        let begin = began_line();
        let start = lines.iter().rposition(|l| l.text == begin)?;
        let run = &lines[start..];
        let mut r = Self {
            began: run[0].at,
            ended: run[0].at,
            ..Self::default()
        };
        let mut tallies: Vec<(u64, u64)> = vec![(run[0].at.unix_ms, 0)];
        let mut ended = false;
        for l in run.iter().skip(1) {
            if l.text == begin {
                break;
            }
            if ended {
                // After the stop: the last tally, written as the run ended, and the logout.
                if l.text.starts_with("Logged out after the stop") {
                    r.logged_out = Some(l.at);
                    break;
                }
                if l.text.starts_with(NAME) && l.at.unix_ms <= r.ended.unix_ms + 2_000 {
                    r.read_line(l, &mut tallies);
                }
                continue;
            }
            r.ended = l.at;
            r.read_line(l, &mut tallies);
            if ends_run(l) {
                ended = true;
                r.stop = Some(l.text.clone());
            }
        }
        if r.stop.is_none() {
            // The log ends while it ran: the crash record may still hold the stop.
            if let Some(stop) = crash
                .and_then(|c| c.stop.as_ref())
                .filter(|s| s.at.unix_ms >= r.began.unix_ms)
            {
                r.stop = Some(stop.text.clone());
                r.ended = stop.at;
            }
        }
        let stopped_by_player = r
            .stop
            .as_deref()
            .is_some_and(|s| s.starts_with("Stopped by you") || s.contains("turned off"));
        if !stopped_by_player {
            r.last_decision = crash
                .filter(|c| {
                    c.stop
                        .as_ref()
                        .is_some_and(|s| s.at.unix_ms >= r.began.unix_ms)
                })
                .and_then(|c| c.decisions.back())
                .map(|d| d.text.clone());
        }
        r.by_hour = by_hour(&tallies, r.began.unix_ms, r.ended.unix_ms);
        Some(r)
    }

    /// The last run in `character`'s log under `settings_dir` (and the file moved aside before
    /// it), with its crash record, and the shops the player's other characters ran meanwhile.
    #[must_use]
    pub fn from_files(settings_dir: &Path, character: &str) -> Option<Self> {
        let path = crate::log::log_path(settings_dir, character);
        let mut lines = read_lines(&path.with_extension("1.log")).unwrap_or_default();
        lines.extend(read_lines(&path).unwrap_or_default());
        let crash = std::fs::read_to_string(crate::log::crash_path(settings_dir, character))
            .ok()
            .map(|t| crash_record(&t));
        let mut r = Self::read(&lines, crash.as_ref())?;
        r.shops = shops(settings_dir, character, r.began, r.ended);
        Some(r)
    }

    fn read_line(&mut self, l: &LogLine, tallies: &mut Vec<(u64, u64)>) {
        let t = l.text.as_str();
        let prefixed = |who: &str| t.strip_prefix(who).and_then(|r| r.strip_prefix(": "));
        if let Some(rest) = prefixed(NAME) {
            if let Some(place) = rest.strip_prefix(HUNTING) {
                self.place = Some(place.trim_end_matches('.').to_owned());
            } else if let Some(nums) = rest.strip_prefix(SO_FAR) {
                self.kills = u32::try_from(first_number(nums).unwrap_or(0)).unwrap_or(u32::MAX);
                self.experience = number_after(nums, "kills, ").unwrap_or(0);
                self.luminance = number_after(nums, "experience, ").unwrap_or(0);
                tallies.push((l.at.unix_ms, self.experience));
            } else if let Some(list) = rest.strip_prefix(USED_SO_FAR) {
                self.components = list
                    .trim_end_matches('.')
                    .split(", ")
                    .filter_map(|p| {
                        let (name, n) = p.rsplit_once(' ')?;
                        Some((name.to_owned(), n.parse().ok()?))
                    })
                    .collect();
            }
        } else if let Some(rest) = prefixed(RECOVERY) {
            if let Some(how) = rest.strip_prefix("Died") {
                let killer = how
                    .split_once(" to ")
                    .map(|(_, k)| k.trim_end_matches('.').to_owned());
                self.deaths.push(DeathRow {
                    at: l.at,
                    killer,
                    ..DeathRow::default()
                });
            } else if rest.starts_with("Came back to life") {
                if let Some(d) = self.deaths.last_mut() {
                    d.vitae = Some(u32::try_from(first_number(rest).unwrap_or(0)).unwrap_or(0));
                }
            } else if rest.starts_with("Back where the hunt began")
                || rest.starts_with("Back where the hunt left off")
            {
                if let Some(d) = self.deaths.last_mut() {
                    d.back = true;
                }
            }
        } else if let Some(rest) = prefixed(CORPSE) {
            if let Some(d) = self.deaths.last_mut() {
                d.corpse = Some(rest.to_owned());
            }
        } else if let Some(rest) = prefixed("Auto-Loot") {
            if rest.starts_with("Took ") {
                self.kept += u32::try_from(first_number(rest).unwrap_or(0)).unwrap_or(0);
            }
        } else if let Some(rest) = prefixed("Auto-Sell") {
            if rest.starts_with("Sold ") {
                self.sold += u32::try_from(first_number(rest).unwrap_or(0)).unwrap_or(0);
                self.sold_for += number_after(rest, " for ").unwrap_or(0);
                self.trips += 1;
            }
        } else if let Some(rest) = prefixed("Buff Others") {
            if let Some(who) = rest.strip_prefix("Buffed ") {
                let landed = who
                    .split_once(": ")
                    .and_then(|(_, n)| first_number(n))
                    .unwrap_or(0);
                let (p, b) = self.buffed.unwrap_or((0, 0));
                self.buffed = Some((p + 1, b + u32::try_from(landed).unwrap_or(0)));
            }
        } else if l.kind == LineKind::Decision && t.contains(" made no progress for ") {
            self.stuck += 1;
            if let Some(d) = t
                .split_once(" made no progress for ")
                .and_then(|(_, r)| r.split_once(", so"))
                .and_then(|(d, _)| parse_spoken(d))
            {
                self.stuck_for += d;
            }
        }
    }

    /// How long it ran.
    #[must_use]
    pub fn lasted(&self) -> Duration {
        Duration::from_millis(self.ended.unix_ms.saturating_sub(self.began.unix_ms))
    }

    /// Why it stopped, after "because", or what happened when the log ends while it ran.
    #[must_use]
    pub fn why(&self) -> Option<String> {
        let s = self.stop.as_deref()?;
        Some(
            if let Some(r) = s.strip_prefix("Automation stopped because ") {
                r.trim_end_matches('.').to_owned()
            } else if s.starts_with("Stopped by you") || s.contains("turned off") {
                "you stopped it".to_owned()
            } else if s.starts_with("Stopped by the panic key") {
                "the panic key was pressed".to_owned()
            } else {
                "the server no longer allows it".to_owned()
            },
        )
    }

    /// The report's first sentences.
    #[must_use]
    pub fn headline(&self) -> String {
        let place = self
            .place
            .as_deref()
            .map_or_else(String::new, |p| format!(" {p}"));
        let mut out = format!("Auto-Combat ran for {}{place}", length_words(self.lasted()));
        match self.why() {
            Some(why) => out.push_str(&format!(
                " and stopped at {} because {why}.",
                clock_words(self.ended)
            )),
            None => out.push_str(&format!(
                ". The log ends at {} while it was still running.",
                clock_words(self.ended)
            )),
        }
        if let Some(at) = self.logged_out {
            out.push_str(&format!(" It logged out at {}.", clock_words(at)));
        }
        out
    }

    /// The line under the experience bars.
    #[must_use]
    pub fn hours_line(&self) -> String {
        let mut out = "Experience each hour.".to_owned();
        if self.by_hour.len() >= 2 {
            let full = &self.by_hour[..self.by_hour.len() - 1];
            if let Some((i, _)) = full.iter().enumerate().min_by_key(|(_, x)| **x) {
                let from = self.began.unix_ms + 3_600_000 * i as u64;
                let to = from + 3_600_000;
                let death = self
                    .deaths
                    .iter()
                    .any(|d| (from..to).contains(&d.at.unix_ms));
                if death {
                    out.push_str(&format!(
                        " The {} hour was slow after a death.",
                        ordinal(i + 1)
                    ));
                }
            }
        }
        out
    }

    /// The report's rows: a name and its lines.
    #[must_use]
    pub fn rows(&self) -> Vec<(String, Vec<String>)> {
        let mut rows = Vec::new();
        let mut xp = grouped(self.experience);
        if self.luminance > 0 {
            xp.push_str(&format!(", and {} luminance", grouped(self.luminance)));
        }
        rows.push(("Experience".to_owned(), vec![xp]));
        rows.push(("Kills".to_owned(), vec![grouped(u64::from(self.kills))]));
        let deaths = if self.deaths.is_empty() {
            vec!["None.".to_owned()]
        } else {
            self.deaths.iter().map(death_line).collect()
        };
        rows.push(("Deaths".to_owned(), deaths));
        let stuck = match self.stuck {
            0 => "Never.".to_owned(),
            n => {
                let times = if n == 1 {
                    "Once".to_owned()
                } else {
                    format!("{n} times")
                };
                let freed = if self
                    .stop
                    .as_deref()
                    .is_some_and(|s| s.contains("made no progress"))
                {
                    "It stopped after the last."
                } else if n == 1 {
                    "It got going again."
                } else {
                    "It got going again each time."
                };
                format!("{times}, {} in all. {freed}", length_words(self.stuck_for))
            }
        };
        rows.push(("Stuck".to_owned(), vec![stuck]));
        rows.push((
            "Kept".to_owned(),
            vec![match self.kept {
                0 => "Nothing.".to_owned(),
                1 => "1 item.".to_owned(),
                n => format!("{} items.", grouped(u64::from(n))),
            }],
        ));
        if self.trips > 0 {
            let items = if self.sold == 1 {
                "1 item".to_owned()
            } else {
                format!("{} items", grouped(u64::from(self.sold)))
            };
            let trips = if self.trips == 1 {
                "1 trip".to_owned()
            } else {
                format!("{} trips", self.trips)
            };
            rows.push((
                "Sold".to_owned(),
                vec![format!(
                    "{items} for {} pyreals on {trips}.",
                    grouped(self.sold_for)
                )],
            ));
        }
        if !self.components.is_empty() {
            let list: Vec<String> = self
                .components
                .iter()
                .map(|(n, c)| format!("{n} {}", grouped(u64::from(*c))))
                .collect();
            rows.push((
                "Components".to_owned(),
                vec![format!("{}.", list.join(", "))],
            ));
        }
        if let Some((players, buffs)) = self.buffed {
            let who = if players == 1 {
                "1 player".to_owned()
            } else {
                format!("{players} players")
            };
            rows.push((
                "Buff Others".to_owned(),
                vec![format!(
                    "Buffed {who} with {} buffs.",
                    grouped(u64::from(buffs))
                )],
            ));
        }
        for s in &self.shops {
            let mut line = format!(
                "{} sold {} for {} pyreals.",
                s.character,
                if s.items == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{} items", grouped(u64::from(s.items)))
                },
                grouped(s.takings)
            );
            match s.restarted {
                0 => {}
                1 => line.push_str(" 1 trade started over after an offer changed."),
                n => line.push_str(&format!(" {n} trades started over after an offer changed.")),
            }
            rows.push(("Shop".to_owned(), vec![line]));
        }
        if let Some(d) = &self.last_decision {
            let d = if d.ends_with('.') {
                d.clone()
            } else {
                format!("{d}.")
            };
            rows.push(("Before it stopped".to_owned(), vec![d]));
        }
        rows
    }
}

fn ordinal(n: usize) -> &'static str {
    const NAMES: [&str; 12] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth", "eleventh", "twelfth",
    ];
    NAMES.get(n.wrapping_sub(1)).copied().unwrap_or("next")
}

/// One death's line.
fn death_line(d: &DeathRow) -> String {
    let mut out = format!("At {}", clock_words(d.at));
    if let Some(k) = &d.killer {
        out.push_str(&format!(" to {k}"));
    }
    match d.vitae {
        Some(v) if v > 0 => out.push_str(&format!(", with {v} percent vitae after.")),
        _ => out.push('.'),
    }
    if let Some(c) = &d.corpse {
        out.push(' ');
        out.push_str(c);
    }
    if d.back {
        out.push_str(" It went back to hunting.");
    } else {
        out.push_str(" It did not get back to hunting.");
    }
    out
}

/// Experience earned in each hour from the tallies `(unix ms, experience so far)`.
fn by_hour(tallies: &[(u64, u64)], began: u64, ended: u64) -> Vec<u64> {
    let at = |t: u64| {
        tallies
            .iter()
            .take_while(|(when, _)| *when <= t)
            .last()
            .map_or(0, |(_, xp)| *xp)
    };
    // The last tally, written as the run ended, may be stamped after the stop line.
    let last = tallies.last().map_or(ended, |(when, _)| (*when).max(ended));
    // A last hour of under a minute counts with the one before it.
    let hours = ended
        .saturating_sub(began)
        .saturating_sub(60_000)
        .div_ceil(3_600_000)
        .max(1);
    (0..hours)
        .map(|h| {
            let from = began + h * 3_600_000;
            let to = if h + 1 == hours {
                last
            } else {
                from + 3_600_000
            };
            at(to).saturating_sub(at(from))
        })
        .collect()
}

/// A crash record file back.
#[must_use]
pub fn crash_record(text: &str) -> CrashRecord {
    let mut c = CrashRecord::default();
    for l in text.lines().filter_map(LogLine::parse) {
        match l.kind {
            LineKind::Stop if c.stop.is_none() => c.stop = Some(l),
            LineKind::Decision => c.decisions.push_back(l),
            _ => {}
        }
    }
    c
}

/// What a shop on each of the player's other characters sold between `began` and `ended`, from
/// their logs' `Shop:` lines.
fn shops(dir: &Path, character: &str, began: WallTime, ended: WallTime) -> Vec<ShopRow> {
    let folder = dir.join(crate::log::LOG_DIR_NAME);
    let own = crate::log::file_stem(character);
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "log")
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s != own && !s.ends_with(".1"))
        })
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|p| {
            let name = p.file_stem()?.to_str()?.to_owned();
            let lines = read_lines(p).ok()?;
            shop_row(&name, &lines, began, ended)
        })
        .collect()
}

/// A shop's row from `character`'s lines between `began` and `ended`; `None` when it sold nothing
/// and nothing started over.
#[must_use]
pub fn shop_row(
    character: &str,
    lines: &[LogLine],
    began: WallTime,
    ended: WallTime,
) -> Option<ShopRow> {
    let mut row = ShopRow {
        character: character.to_owned(),
        ..ShopRow::default()
    };
    for l in lines
        .iter()
        .filter(|l| (began.unix_ms..=ended.unix_ms).contains(&l.at.unix_ms))
    {
        let Some(rest) = l.text.strip_prefix("Shop: ") else {
            continue;
        };
        if rest.starts_with("Sold ") {
            row.items += u32::try_from(first_number(rest).unwrap_or(0)).unwrap_or(0);
            row.takings += number_after(rest, " for ").unwrap_or(0);
        } else if rest.contains("started over") {
            row.restarted += 1;
        }
    }
    (row.items > 0 || row.restarted > 0).then_some(row)
}
