//! The client's log: the one subscriber for every crate's `tracing` events (and, bridged, the
//! `log` records of the dependencies that use that facade instead).
//!
//! Configured by [`Config`] alone -- `--log <filter>` or `[Log] Level=`, `--log-file` or
//! `[Log] File=`, and `--log-spans` -- and never by the environment. The default is `info`. The
//! live diagnostic traces are the `pyreal::trace::net`, `::camera`, `::raise` and `::notice`
//! targets at `debug`: `--log info,pyreal::trace=debug` shows all four.
//!
//! * **stderr**, always: one compact line per event, `LEVEL target: message`, with no timestamp,
//!   so that two runs of the same deterministic scene write the same bytes (the headless capture's
//!   three-run comparison reads this stream).
//! * **`<binary>.log`** beside the preferences file, with `--log-file`: the same lines with a
//!   UTC timestamp, appended, so a run started from the launcher with no console still leaves a
//!   record. Several clients may share it, so each run starts with a line naming its process.
//!   Past [`FILE_CAP_BYTES`](crate::logging::FILE_CAP_BYTES) it is moved aside to
//!   `<binary>.1.log`, over the last one moved there.
//!
//! * **`<folder>/<name>.log`** ([`monitor_name`](crate::logging::monitor_name)), with
//!   `--monitor <folder>`: the same lines as the file above, for this run alone.
//!
//! * **the recent lines** in memory ([`pyreal_client_runtime::bug_report::ring::RECENT`]): the
//!   same lines with a UTC timestamp, the last 2,000 or 512 KiB, for a bug report.
//!
//! Both are written off the frame: a line is handed to a writer thread, so a slow disk or console
//! does not stall the frame that logged it (a plugin's console line, written in its entry, once
//! held a frame 59 ms). The order of the lines is kept, and the thread is drained when the run
//! ends.

use pyreal_client_runtime::config::Config;

use crate::Product;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// The most bytes the log file takes before it is moved aside.
pub const FILE_CAP_BYTES: u64 = 32 << 20;

/// The most bytes of a run's last lines each of its two files takes.
const LAST_LINES_CAP_BYTES: u64 = 256 << 10;

/// The log file, held to a size. Other clients may add to it and move it aside too.
struct LogFile {
    path: std::path::PathBuf,
    /// Where a full file is moved.
    aside: std::path::PathBuf,
    cap: u64,
    file: std::fs::File,
}

impl LogFile {
    /// Open (or create) the file at `path` to add to.
    fn open(path: std::path::PathBuf, cap: u64) -> std::io::Result<Self> {
        let aside = path.with_extension("1.log");
        Self::open_with(path, aside, cap)
    }

    fn open_with(
        path: std::path::PathBuf,
        aside: std::path::PathBuf,
        cap: u64,
    ) -> std::io::Result<Self> {
        let file = Self::append(&path)?;
        Ok(Self {
            path,
            aside,
            cap,
            file,
        })
    }

    fn append(path: &std::path::Path) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    }

    /// Add one line, moving the file aside first if it would pass its cap. A line that finds a
    /// full file that will not move is left out.
    fn write(&mut self, line: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        let full = |held: u64| held > 0 && held + line.len() as u64 > self.cap;
        // The open file's own length: other clients' lines count, and a file another client moved
        // aside still reads as full here.
        if full(self.file.metadata()?.len()) {
            if std::fs::metadata(&self.path).is_ok_and(|m| full(m.len())) {
                std::fs::rename(&self.path, &self.aside)?;
            }
            self.file = Self::append(&self.path)?;
        }
        self.file.write_all(line)
    }
}

/// The name of this run's files in the folder `--monitor` gives: its process and its start.
#[must_use]
pub fn monitor_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        format!("{at}-{}", std::process::id())
    })
}

/// Where a finished line goes, or the run's end.
enum Line {
    Stderr(Vec<u8>),
    File(Vec<u8>),
    /// The run is over: every line sent before this is written, and the thread ends. The
    /// installed subscriber keeps its way to the thread for as long as the process lives, so the
    /// thread is told to end rather than waiting for every way to it to close.
    End,
}

/// The log's writer thread, and the way to it. Dropping it drains the thread and ends it: the
/// product holds it to the end of the run.
pub struct Guard {
    tx: std::sync::Mutex<Option<std::sync::mpsc::Sender<Line>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard").finish_non_exhaustive()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut tx) = self.tx.lock() {
            if let Some(tx) = tx.take() {
                let _ = tx.send(Line::End);
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A `tracing` writer that collects one event's bytes and hands them to the writer thread.
struct OffFrame {
    tx: std::sync::mpsc::Sender<Line>,
    file: bool,
}

/// One event's bytes on their way to the writer thread, sent when the event is finished.
struct Buffered {
    tx: std::sync::mpsc::Sender<Line>,
    file: bool,
    bytes: Vec<u8>,
}

impl std::io::Write for Buffered {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Buffered {
    fn drop(&mut self) {
        let bytes = std::mem::take(&mut self.bytes);
        if !bytes.is_empty() {
            let _ = self.tx.send(if self.file {
                Line::File(bytes)
            } else {
                Line::Stderr(bytes)
            });
        }
    }
}

/// A `tracing` writer that keeps each finished line in the recent lines.
struct Recent;

/// One event's bytes on their way to the recent lines.
struct RecentLine(Vec<u8>);

impl std::io::Write for RecentLine {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for RecentLine {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            pyreal_client_runtime::bug_report::ring::RECENT.push(&String::from_utf8_lossy(&self.0));
        }
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Recent {
    type Writer = RecentLine;
    fn make_writer(&'a self) -> RecentLine {
        RecentLine(Vec::new())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for OffFrame {
    type Writer = Buffered;
    fn make_writer(&'a self) -> Buffered {
        Buffered {
            tx: self.tx.clone(),
            file: self.file,
            bytes: Vec::new(),
        }
    }
}

/// Install the log for `cfg`. Called once, before anything that logs; the answer is held to the
/// end of the run.
#[must_use]
pub fn install<P: Product>(cfg: &Config) -> Guard {
    let (tx, rx) = std::sync::mpsc::channel::<Line>();
    let file_name = format!("{}.log", P::BINARY_NAME);
    let (filter, refused) = match cfg.log_filter.as_deref().map(str::parse::<Targets>) {
        None => (Targets::new().with_default(LevelFilter::INFO), None),
        Some(Ok(t)) => (t, None),
        Some(Err(e)) => (Targets::new().with_default(LevelFilter::INFO), Some(e)),
    };
    let spans = if cfg.log_spans {
        FmtSpan::CLOSE
    } else {
        FmtSpan::NONE
    };
    let stderr = tracing_subscriber::fmt::layer()
        .compact()
        .without_time()
        .with_span_events(spans.clone())
        .with_writer(OffFrame {
            tx: tx.clone(),
            file: false,
        });
    let recent = tracing_subscriber::fmt::layer()
        .compact()
        .with_span_events(spans.clone())
        .with_writer(Recent);
    let path = cfg
        .preferences_file
        .parent()
        .map_or_else(|| file_name.clone().into(), |d| d.join(&file_name));
    let mut sinks = Vec::new();
    let mut unopened = Vec::new();
    let monitored = cfg.monitor.as_ref().map(|d| {
        let _ = std::fs::create_dir_all(d);
        d.join(format!("{}.log", monitor_name()))
    });
    for path in cfg.log_file.then_some(path).into_iter().chain(monitored) {
        match LogFile::open(path.clone(), FILE_CAP_BYTES) {
            Ok(f) => sinks.push(f),
            Err(e) => unopened.push((path, e)),
        }
    }
    let files: Vec<_> = sinks.iter().map(|f| f.path.clone()).collect();
    // This run's last lines beside its crash log, for a report made after a run that ended badly.
    if let Some(log) = crate::crashlog::path::<P>() {
        let [aside, now] = crate::folders::last_lines_paths(&log);
        for old in [&aside, &now] {
            let _ = std::fs::remove_file(old);
        }
        // Where it won't open, a report goes without it.
        sinks.extend(LogFile::open_with(now, aside, LAST_LINES_CAP_BYTES).ok());
    }
    let file = (!sinks.is_empty()).then(|| {
        tracing_subscriber::fmt::layer()
            .compact()
            .with_span_events(spans)
            .with_writer(OffFrame {
                tx: tx.clone(),
                file: true,
            })
    });
    let thread = writer(rx, sinks);
    // `try_init` also installs the bridge that turns `log` records into events. It fails only
    // if a subscriber is already installed, which in this binary nothing else does.
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(stderr)
        .with(recent)
        .with(file)
        .try_init();
    if let Some(e) = refused {
        tracing::warn!(
            "the log filter {:?} is not one this client reads ({e}); logging at info",
            cfg.log_filter.as_deref().unwrap_or_default()
        );
    }
    for (path, e) in unopened {
        tracing::warn!("the log file {} would not open: {e}", path.display());
    }
    for path in files {
        tracing::info!(
            "log file {}, process {}",
            path.display(),
            std::process::id()
        );
    }
    Guard {
        tx: std::sync::Mutex::new(Some(tx)),
        thread,
    }
}

/// The writer thread: each line to stderr or the file, in the order sent, until the run's end.
fn writer(
    rx: std::sync::mpsc::Receiver<Line>,
    mut sinks: Vec<LogFile>,
) -> Option<std::thread::JoinHandle<()>> {
    use std::io::Write as _;
    std::thread::Builder::new()
        .name("log".into())
        .spawn(move || {
            let mut err = std::io::stderr();
            for line in rx {
                match line {
                    Line::Stderr(b) => {
                        let _ = err.write_all(&b);
                    }
                    Line::File(b) => {
                        for f in &mut sinks {
                            let _ = f.write(&b);
                        }
                    }
                    Line::End => break,
                }
            }
            let _ = err.flush();
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{writer, Guard, Line, LogFile};

    /// A flood of lines from two clients leaves the log file and the one moved aside within the
    /// cap, the newest lines in them.
    #[test]
    fn a_flood_leaves_the_log_file_and_the_one_moved_aside_within_the_cap() {
        const CAP: u64 = 1000;
        let dir = std::env::temp_dir().join(format!("pyreal-log-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let path = dir.join("pyreal.log");
        let open = || LogFile::open(path.clone(), CAP).expect("the log opens");
        let (mut one, mut two) = (open(), open());
        for i in 0..5000 {
            let from = if i % 3 == 0 { &mut two } else { &mut one };
            from.write(format!("line {i}\n").as_bytes())
                .expect("written");
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let (aside, now) = (read("pyreal.1.log"), read("pyreal.log"));
        let files = std::fs::read_dir(&dir).map_or(0, Iterator::count);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(files, 2);
        assert!(aside.len() as u64 <= CAP && now.len() as u64 <= CAP);
        let kept = format!("{aside}{now}");
        let first: usize = kept
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("line "))
            .and_then(|n| n.parse().ok())
            .expect("a whole line");
        let want: String = (first..5000).map(|i| format!("line {i}\n")).collect();
        assert_eq!(kept, want, "every line since the first kept, in order");
        assert!(kept.len() as u64 > CAP);
    }

    /// A log that starts over the cap, as an older version's may, is moved aside by the first
    /// line.
    #[test]
    fn a_log_already_over_the_cap_is_moved_aside_whole() {
        let dir = std::env::temp_dir().join(format!("pyreal-log-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let path = dir.join("pyreal.log");
        std::fs::write(&path, "x".repeat(500)).expect("written");
        let mut log = LogFile::open(path.clone(), 100).expect("the log opens");
        log.write(b"new\n").expect("written");
        let sizes = [dir.join("pyreal.1.log"), path]
            .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or_default());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(sizes, [500, 4]);
    }

    /// Dropping the run's guard ends the writer thread at once, though the installed subscriber
    /// still holds a way to it (as it does for as long as the process lives), and every line sent
    /// before the end is written.
    #[test]
    fn the_runs_end_ends_the_log_writer_while_the_subscriber_still_holds_a_way_to_it() {
        let path = std::env::temp_dir().join(format!("pyreal-log-end-{}.log", std::process::id()));
        let own = path.with_extension("own.log");
        let files = [&path, &own]
            .map(|p| LogFile::open(p.clone(), super::FILE_CAP_BYTES).expect("a scratch file"));
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = writer(rx, files.into());
        let subscriber = tx.clone();
        tx.send(Line::File(b"the last line\n".to_vec()))
            .expect("the writer is there");
        let guard = Guard {
            tx: std::sync::Mutex::new(Some(tx)),
            thread,
        };
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(guard);
            let _ = done.send(());
        });
        let returned = ended
            .recv_timeout(std::time::Duration::from_secs(10))
            .is_ok();
        let written = [path, own].map(|p| {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let _ = std::fs::remove_file(&p);
            text
        });
        drop(subscriber);
        assert!(
            returned,
            "the guard's drop returned: the writer thread ended"
        );
        assert_eq!(
            written, ["the last line\n"; 2],
            "the lines sent before the end are written, to a monitored run's own file too"
        );
    }
}
