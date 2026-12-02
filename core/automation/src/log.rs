//! The log: every decision, refusal and stop as one timed line, kept for the session and written
//! to a file per character; and the crash record of the last decisions before a stop.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crate::clock::{format_wall, parse_wall, WallTime};

/// The folder under the settings folder the logs go in.
pub const LOG_DIR_NAME: &str = "automation";
/// How many lines the session keeps in memory; older ones are still in the file.
pub const SESSION_LINES: usize = 20_000;
/// How many decisions the crash record keeps.
pub const CRASH_DECISIONS: usize = 200;
/// How large a log file grows before it is moved aside for a new one.
pub const FILE_CAP_BYTES: u64 = 1 << 20;

/// What a line records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineKind {
    /// The controller chose, started or finished something.
    Decision,
    /// The policy refused something.
    Refusal,
    /// The run stopped or paused, and why.
    Stop,
    /// Anything else worth a line: a feature turned on, a resume.
    Note,
}

impl LineKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::Refusal => "refusal",
            Self::Stop => "stop",
            Self::Note => "note",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Decision, Self::Refusal, Self::Stop, Self::Note]
            .into_iter()
            .find(|k| k.name() == s)
    }
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub at: WallTime,
    pub kind: LineKind,
    pub text: String,
    /// Routine detail: kept in the file and the Automation window's Log, left off the chat's
    /// Automation tab. Not written to the file.
    pub routine: bool,
}

impl LogLine {
    #[must_use]
    pub fn new(at: WallTime, kind: LineKind, text: &str) -> Self {
        // One line: no tabs or line breaks inside it.
        let text = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        Self {
            at,
            kind,
            text,
            routine: false,
        }
    }

    /// The same, as routine detail.
    #[must_use]
    pub fn routine(mut self) -> Self {
        self.routine = true;
        self
    }

    /// As the file holds it: time, kind and text, tab separated.
    #[must_use]
    pub fn to_line(&self) -> String {
        format!(
            "{}\t{}\t{}",
            format_wall(self.at),
            self.kind.name(),
            self.text
        )
    }

    /// A line of the file.
    #[must_use]
    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, '\t');
        let at = parse_wall(parts.next()?)?;
        let kind = LineKind::parse(parts.next()?)?;
        let text = parts.next()?.to_owned();
        Some(Self {
            at,
            kind,
            text,
            routine: false,
        })
    }
}

/// The last decisions before a stop, and the stop's reason.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CrashRecord {
    pub decisions: VecDeque<LogLine>,
    pub stop: Option<LogLine>,
}

impl CrashRecord {
    fn note(&mut self, line: &LogLine) {
        match line.kind {
            LineKind::Decision => {
                if self.decisions.len() == CRASH_DECISIONS {
                    self.decisions.pop_front();
                }
                self.decisions.push_back(line.clone());
            }
            LineKind::Stop => self.stop = Some(line.clone()),
            LineKind::Refusal | LineKind::Note => {}
        }
    }

    /// As text: the stop first, then the decisions oldest first.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if let Some(stop) = &self.stop {
            out.push_str(&stop.to_line());
            out.push('\n');
        }
        for d in &self.decisions {
            out.push_str(&d.to_line());
            out.push('\n');
        }
        out
    }
}

/// A character's log file, moved aside to `<name>.1.log` once it passes its cap.
#[derive(Debug)]
pub struct LogFile {
    path: PathBuf,
    cap: u64,
    file: File,
    written: u64,
}

impl LogFile {
    /// Open (or create) the file at `path` to add to.
    ///
    /// # Errors
    /// When the folder can't be made or the file can't be opened.
    pub fn open(path: PathBuf, cap: u64) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            path,
            cap,
            file,
            written,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file the old lines are moved to.
    #[must_use]
    pub fn rotated_path(&self) -> PathBuf {
        rotated(&self.path)
    }

    /// Add one line, moving the file aside first if it would pass its cap.
    ///
    /// # Errors
    /// When the file can't be written or moved.
    pub fn write(&mut self, line: &LogLine) -> io::Result<()> {
        let text = format!("{}\n", line.to_line());
        let len = text.len() as u64;
        if self.written > 0 && self.written + len > self.cap {
            std::fs::rename(&self.path, rotated(&self.path))?;
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            self.written = 0;
        }
        self.file.write_all(text.as_bytes())?;
        self.written += len;
        Ok(())
    }
}

fn rotated(path: &Path) -> PathBuf {
    path.with_extension("1.log")
}

/// A character's name as a file name: letters, digits, spaces, `-` and `'` kept, the rest
/// (dots and slashes among them) `_`.
#[must_use]
pub fn file_stem(character: &str) -> String {
    let s: String = character
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "_".to_owned()
    } else {
        s
    }
}

/// Where `character`'s log is kept under the settings folder `settings_dir`.
#[must_use]
pub fn log_path(settings_dir: &Path, character: &str) -> PathBuf {
    settings_dir
        .join(LOG_DIR_NAME)
        .join(format!("{}.log", file_stem(character)))
}

/// Where `character`'s last crash record is kept.
#[must_use]
pub fn crash_path(settings_dir: &Path, character: &str) -> PathBuf {
    settings_dir
        .join(LOG_DIR_NAME)
        .join(format!("{}.last-stop.txt", file_stem(character)))
}

/// Every line of a log file; lines that don't read are skipped.
///
/// # Errors
/// When the file can't be read.
pub fn read_lines(path: &Path) -> io::Result<Vec<LogLine>> {
    let f = File::open(path)?;
    let mut out = Vec::new();
    for line in BufReader::new(f).lines() {
        if let Some(l) = LogLine::parse(&line?) {
            out.push(l);
        }
    }
    Ok(out)
}

/// The session's log: its lines, the crash record and the character's file.
#[derive(Debug, Default)]
pub struct Log {
    lines: VecDeque<LogLine>,
    crash: CrashRecord,
    file: Option<LogFile>,
    crash_file: Option<PathBuf>,
    /// Why the file stopped being written, if it did.
    file_error: Option<String>,
}

impl Log {
    /// A log kept in memory only.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// A log written to `character`'s file under `settings_dir` too. A file that won't open
    /// leaves the log in memory, with the reason in [`Self::file_error`].
    #[must_use]
    pub fn for_character(settings_dir: &Path, character: &str) -> Self {
        let mut log = Self {
            crash_file: Some(crash_path(settings_dir, character)),
            ..Self::default()
        };
        match LogFile::open(log_path(settings_dir, character), FILE_CAP_BYTES) {
            Ok(f) => log.file = Some(f),
            Err(e) => log.file_error = Some(e.to_string()),
        }
        log
    }

    /// The same, with its own file cap.
    #[must_use]
    pub fn with_file(file: LogFile, crash_file: Option<PathBuf>) -> Self {
        Self {
            file: Some(file),
            crash_file,
            ..Self::default()
        }
    }

    /// Add a line.
    pub fn push(&mut self, line: LogLine) {
        self.crash.note(&line);
        if let Some(f) = &mut self.file {
            if let Err(e) = f.write(&line) {
                self.file_error = Some(e.to_string());
                self.file = None;
            }
        }
        if self.lines.len() == SESSION_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    /// The session's lines, oldest first.
    pub fn lines(&self) -> impl ExactSizeIterator<Item = &LogLine> {
        self.lines.iter()
    }

    #[must_use]
    pub fn last(&self) -> Option<&LogLine> {
        self.lines.back()
    }

    #[must_use]
    pub fn crash_record(&self) -> &CrashRecord {
        &self.crash
    }

    /// Write the crash record to its file, after a stop the player didn't ask for.
    pub fn save_crash_record(&mut self) {
        if let Some(path) = &self.crash_file {
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, self.crash.to_text()));
            if let Err(e) = written {
                self.file_error = Some(e.to_string());
            }
        }
    }

    #[must_use]
    pub fn file_path(&self) -> Option<&Path> {
        self.file.as_ref().map(LogFile::path)
    }

    #[must_use]
    pub fn file_error(&self) -> Option<&str> {
        self.file_error.as_deref()
    }
}
