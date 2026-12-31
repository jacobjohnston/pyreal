//! What Pyreal's memory goes to, by owner ([`Reading`]): the engine's own count of its graphics
//! memory, the device's figure, and the heap as the system counts it. The parts add up to the
//! process's total.
//!
//! A few readings of the run are kept in memory ([`History`]) and go out with a bug report
//! ([`text`]). A run given `--monitor <folder>`, as AC Server Host starts it, also writes one every
//! [`EVERY`] to `<folder>/<name>.jsonl` ([`Writer`]), with its log beside it.
//!
//! Nothing here names the account, the character or the world.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::app::App;

/// How often a monitored run writes a reading.
pub const EVERY: Duration = Duration::from_secs(5);
/// How often a reading is kept for a bug report, to begin with.
const KEEP_EVERY: Duration = Duration::from_secs(60);
/// The readings kept; every other one goes when there are more, and they come half as often.
const KEPT: usize = 24;

/// What a part of the memory is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The graphics card's: on a Mac it is the same memory as the rest.
    Graphics,
    /// The game's own.
    Game,
    /// What the system holds for the game.
    System,
}

impl Kind {
    const fn word(self) -> &'static str {
        match self {
            Self::Graphics => "graphics",
            Self::Game => "game",
            Self::System => "system",
        }
    }
}

/// One owner's memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    pub bytes: u64,
}

/// The process's memory at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    /// Seconds into the run.
    pub at: u64,
    pub total: u64,
    pub peak: Option<u64>,
    pub low_power: bool,
    pub parts: Vec<Part>,
    /// How many of each thing is held.
    pub counts: Vec<(&'static str, u64)>,
}

/// What [`Reading::of`] is made from.
#[derive(Debug, Clone, Default)]
pub struct Measures {
    pub total: u64,
    /// The engine's own count, by owner, and the device's figure.
    pub engine: Vec<(&'static str, u64)>,
    pub device: Option<u64>,
    pub kinds: Option<pyreal_desktop::power::MemoryKinds>,
    /// The game's own holders that count themselves.
    pub known: Vec<(&'static str, u64)>,
    pub counts: Vec<(&'static str, u64)>,
}

/// "GAME TEXTURES" as "Game textures".
fn sentence(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut c = lower.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

impl Reading {
    /// The parts of `m`, adding up to its total: a remainder is a part of its own.
    #[must_use]
    pub fn of(m: &Measures) -> Self {
        let mut parts: Vec<Part> = Vec::new();
        let mut left = m.total;
        let mut add = |kind, name: String, bytes: u64| {
            let bytes = bytes.min(left);
            left -= bytes;
            if bytes > 0 {
                parts.push(Part { kind, name, bytes });
            }
        };
        let mut heap = m.kinds.map_or(0, |k| k.heap_used);
        for (name, bytes) in &m.known {
            add(Kind::Game, (*name).to_owned(), *bytes);
            heap = heap.saturating_sub(*bytes);
        }
        add(Kind::Game, "Other game data".to_owned(), heap);
        let mut counted = 0;
        for (name, bytes) in &m.engine {
            add(Kind::Graphics, sentence(name), *bytes);
            counted += bytes;
        }
        let device = m.device.unwrap_or(0).saturating_sub(counted);
        add(Kind::Graphics, "Other graphics".to_owned(), device);
        let driver = m.kinds.map_or(0, |k| k.graphics);
        add(
            Kind::Graphics,
            "Graphics driver".to_owned(),
            driver.saturating_sub(m.device.unwrap_or(0).max(counted)),
        );
        if let Some(k) = m.kinds {
            add(
                Kind::System,
                "Freed, not given back".to_owned(),
                k.heap_free,
            );
        }
        add(Kind::System, "Everything else".to_owned(), u64::MAX);
        Self {
            at: 0,
            total: m.total,
            peak: m.kinds.map(|k| k.peak),
            low_power: false,
            parts,
            counts: m.counts.clone(),
        }
    }

    /// `app`'s memory now; `None` where the system gives no total.
    #[must_use]
    pub fn now(app: &App) -> Option<Self> {
        let total = pyreal_client_runtime::monitor::read()?.memory_bytes;
        let r = app.renderer();
        let video = r.video_memory();
        let kinds = pyreal_desktop::power::memory_kinds();
        let mut known = Vec::new();
        if let Some(a) = app.audio.as_ref() {
            known.push(("Sounds", a.assets().bytes()));
        }
        if let Some(h) = app.shell().horizon() {
            known.push(("Interface pictures", h.ui.art.bytes()));
        }
        let scene = r.engine.scene.counts();
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let mut counts = vec![
            ("Objects drawn", count(scene.instances)),
            ("Models", count(scene.meshes)),
            ("Pictures", count(r.engine.materials.live_textures())),
            ("Materials", count(r.engine.materials.live_materials())),
            ("Upscalers kept", count(r.upscalers_kept())),
        ];
        if let Some(k) = kinds {
            counts.push(("Heap blocks", k.heap_blocks));
        }
        let mut reading = Self::of(&Measures {
            total,
            engine: video.as_ref().map(|v| v.parts.clone()).unwrap_or_default(),
            device: video.and_then(|v| v.device).map(|d| d.used),
            kinds,
            known,
            counts,
        });
        reading.low_power = app.monitor.figures().is_some_and(|f| f.low_power);
        Some(reading)
    }
}

/// The run's readings kept for a bug report: the first, and later ones spread over the run.
#[derive(Debug)]
pub struct History {
    readings: Vec<Reading>,
    every: Duration,
}

impl History {
    const fn new() -> Self {
        Self {
            readings: Vec::new(),
            every: KEEP_EVERY,
        }
    }

    /// Keep `r`, thinning those kept when there are too many.
    pub fn push(&mut self, r: Reading) {
        if self.readings.len() >= KEPT {
            let mut i = 0;
            self.readings.retain(|_| {
                i += 1;
                i % 2 == 1
            });
            self.every = self.every.saturating_mul(2);
        }
        self.readings.push(r);
    }
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

/// This run's readings.
static HISTORY: Mutex<History> = Mutex::new(History::new());

const fn megabytes(bytes: u64) -> u64 {
    bytes >> 20
}

/// `readings`, then `now` by owner beside the first one, as text.
#[must_use]
pub fn table(readings: &[Reading], now: &Reading) -> String {
    let mut out = format!("memory by owner, {} MB in all", megabytes(now.total));
    if let Some(p) = now.peak {
        let _ = write!(out, ", {} MB at most", megabytes(p));
    }
    out.push('\n');
    let first = readings.first().unwrap_or(now);
    for p in &now.parts {
        let was = first
            .parts
            .iter()
            .find(|f| f.name == p.name)
            .map_or(0, |f| f.bytes);
        let _ = writeln!(
            out,
            "  {} ({}): {} MB, {} MB at {} s",
            p.name,
            p.kind.word(),
            megabytes(p.bytes),
            megabytes(was),
            first.at
        );
    }
    for (name, n) in &now.counts {
        let was = first
            .counts
            .iter()
            .find(|(f, _)| f == name)
            .map_or(0, |(_, n)| *n);
        let _ = writeln!(out, "  {name}: {n}, {was} at {} s", first.at);
    }
    let over: Vec<String> = readings
        .iter()
        .map(|r| {
            let low = if r.low_power { " low-power" } else { "" };
            format!("{} s {} MB{low}", r.at, megabytes(r.total))
        })
        .collect();
    if !over.is_empty() {
        let _ = writeln!(out, "  over the run: {}", over.join(", "));
    }
    out
}

/// The memory's part of a bug report, or nothing where the system gives no total.
#[must_use]
pub fn text(app: &App) -> String {
    let Some(now) = Reading::now(app) else {
        return String::new();
    };
    HISTORY
        .lock()
        .map_or_else(|_| String::new(), |h| table(&h.readings, &now))
}

/// A monitored run's readings, written to its file away from the frame.
#[derive(Debug)]
struct Writer(std::sync::mpsc::Sender<String>);

impl Writer {
    /// Starts `path` with the line `header`.
    fn open(path: PathBuf, header: String) -> std::io::Result<Self> {
        use std::io::Write as _;
        let mut file = std::fs::File::create(path)?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::Builder::new()
            .name("monitor".into())
            .spawn(move || {
                for line in rx {
                    if writeln!(file, "{line}").is_err() {
                        return;
                    }
                }
            })?;
        let _ = tx.send(header);
        Ok(Self(tx))
    }
}

/// Seconds since 1970.
fn unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// The readings, stepped once a frame.
#[derive(Debug)]
pub struct MemoryWatch {
    started: Instant,
    kept_at: Option<Instant>,
    wrote_at: Option<Instant>,
    writer: Option<Writer>,
    opened: bool,
}

impl Default for MemoryWatch {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            kept_at: None,
            wrote_at: None,
            writer: None,
            opened: false,
        }
    }
}

impl MemoryWatch {
    /// Keeps a reading, and writes one where the run is monitored, when each is due.
    pub fn step(&mut self, app: &App) {
        if !self.opened {
            self.opened = true;
            if let Some(folder) = &app.config().monitor {
                self.open(app, folder);
            }
        }
        let every = HISTORY.lock().map_or(KEEP_EVERY, |h| h.every);
        let due = |at: Option<Instant>, every| at.is_none_or(|t| t.elapsed() >= every);
        // The first reading waits for the start to be over.
        let keep = due(self.kept_at, every) && self.started.elapsed() >= KEEP_EVERY / 2;
        let write = self.writer.is_some() && due(self.wrote_at, EVERY);
        if !keep && !write {
            return;
        }
        let Some(mut r) = Reading::now(app) else {
            return;
        };
        r.at = self.started.elapsed().as_secs();
        if write {
            self.wrote_at = Some(Instant::now());
            if let Some(w) = &self.writer {
                let _ = w.0.send(line(&r, app.monitor.figures().as_ref(), unix()));
            }
        }
        if keep {
            self.kept_at = Some(Instant::now());
            if let Ok(mut h) = HISTORY.lock() {
                h.push(r);
            }
        }
    }

    fn open(&mut self, app: &App, folder: &Path) {
        let r = app.renderer();
        let header = serde_json::json!({
            "pyreal": 1,
            "pid": std::process::id(),
            "started": unix(),
            "version": env!("CARGO_PKG_VERSION"),
            "commit": option_env!("PYREAL_BUILD_COMMIT").unwrap_or("unknown"),
            "system": crate::bug_report::os_name(),
            "graphics": r.adapter_name(),
            "exe": std::env::current_exe().ok().map(|p| p.display().to_string()),
            "every": EVERY.as_secs(),
        });
        let path = folder.join(format!("{}.jsonl", pyreal_desktop::logging::monitor_name()));
        match Writer::open(path, header.to_string()) {
            Ok(w) => self.writer = Some(w),
            Err(e) => tracing::warn!("--monitor {}: {e}", folder.display()),
        }
    }
}

/// `r` as a line of a monitored run's file, with the Client Monitor's `figures`, at `t`.
#[must_use]
pub fn line(
    r: &Reading,
    figures: Option<&pyreal_client_runtime::monitor::Figures>,
    t: f64,
) -> String {
    let parts: Vec<serde_json::Value> = r
        .parts
        .iter()
        .map(|p| serde_json::json!({"kind": p.kind.word(), "name": p.name, "bytes": p.bytes}))
        .collect();
    let counts: serde_json::Map<String, serde_json::Value> = r
        .counts
        .iter()
        .map(|(n, c)| ((*n).to_owned(), (*c).into()))
        .collect();
    let mut o = serde_json::json!({
        "t": t,
        "memory": r.total,
        "peak": r.peak,
        "low_power": r.low_power,
        "parts": parts,
        "counts": counts,
    });
    if let Some(f) = figures {
        o["cpu"] = (f64::from(f.cpu_now) * 100.0).into();
        o["power"] = f64::from(f.watts).into();
        o["frames"] = f.frames.into();
        o["graphics"] = f.graphics.into();
    }
    o.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn measures() -> Measures {
        Measures {
            total: 2000 * MB,
            engine: vec![("FRAME PICTURES", 300 * MB), ("GAME TEXTURES", 200 * MB)],
            device: Some(600 * MB),
            kinds: Some(pyreal_desktop::power::MemoryKinds {
                total: 2000 * MB,
                peak: 2500 * MB,
                heap_used: 700 * MB,
                heap_blocks: 1000,
                heap_free: 200 * MB,
                graphics: 750 * MB,
            }),
            known: vec![("Sounds", 50 * MB)],
            counts: vec![("Models", 12)],
        }
    }

    #[test]
    fn the_parts_add_up_to_the_total_with_the_remainders_named() {
        let r = Reading::of(&measures());
        let of = |n: &str| r.parts.iter().find(|p| p.name == n).map(|p| p.bytes / MB);
        assert_eq!(of("Sounds"), Some(50));
        assert_eq!(of("Other game data"), Some(650));
        assert_eq!(of("Frame pictures"), Some(300));
        assert_eq!(of("Other graphics"), Some(100));
        assert_eq!(of("Freed, not given back"), Some(200));
        assert_eq!(of("Graphics driver"), Some(150));
        assert_eq!(of("Everything else"), Some(350));
        assert_eq!(r.parts.iter().map(|p| p.bytes).sum::<u64>(), r.total);
        // Counts that overlap never pass the total.
        let r = Reading::of(&Measures {
            total: 800 * MB,
            ..measures()
        });
        assert_eq!(r.parts.iter().map(|p| p.bytes).sum::<u64>(), 800 * MB);
    }

    #[test]
    fn a_long_run_keeps_its_first_reading_and_few_others() {
        let mut h = History::default();
        for at in 0..1000 {
            h.push(Reading {
                at,
                ..Reading::default()
            });
        }
        assert!(h.readings.len() <= KEPT, "{}", h.readings.len());
        assert_eq!(h.readings[0].at, 0);
        assert_eq!(h.readings.last().map(|r| r.at), Some(999));
        assert!(h.every > KEEP_EVERY);
    }

    #[test]
    fn a_report_names_each_owner_now_and_at_the_start() {
        let first = Reading {
            at: 60,
            ..Reading::of(&Measures {
                total: 1500 * MB,
                ..measures()
            })
        };
        let t = table(&[first], &Reading::of(&measures()));
        assert!(
            t.starts_with("memory by owner, 2000 MB in all, 2500 MB at most\n"),
            "{t}"
        );
        assert!(
            t.contains("  Everything else (system): 350 MB, 0 MB at 60 s\n"),
            "{t}"
        );
        assert!(t.contains("  Models: 12, 12 at 60 s\n"), "{t}");
        assert!(t.ends_with("  over the run: 60 s 1500 MB\n"), "{t}");
    }

    #[test]
    fn a_monitored_runs_line_is_json_with_its_parts() {
        let v: serde_json::Value =
            serde_json::from_str(&line(&Reading::of(&measures()), None, 12.5)).unwrap();
        assert_eq!(v["t"], 12.5);
        assert_eq!(v["memory"], 2000 * MB);
        assert_eq!(v["parts"][0]["name"], "Sounds");
        assert_eq!(v["counts"]["Models"], 12);
    }
}
