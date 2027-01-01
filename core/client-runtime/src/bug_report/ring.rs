//! The log's last lines. The binary's log subscriber pushes each finished line into
//! [`RECENT`](crate::bug_report::ring::RECENT) (with its UTC time, at the log's own filter), and a
//! bug report reads them back. Nothing here is written to disk.

use std::collections::VecDeque;
use std::sync::Mutex;

/// The most lines kept.
pub const MAX_LINES: usize = 2000;

/// The most bytes kept, counting each line's text.
pub const MAX_BYTES: usize = 512 * 1024;

/// The lines, oldest first, within [`MAX_LINES`] and [`MAX_BYTES`].
#[derive(Debug)]
pub struct LogRing {
    inner: Mutex<Inner>,
    max_lines: usize,
    max_bytes: usize,
}

#[derive(Debug)]
struct Inner {
    lines: VecDeque<String>,
    bytes: usize,
}

/// The run's log lines, filled by the subscriber the binary installs.
pub static RECENT: LogRing = LogRing::with_limits(MAX_LINES, MAX_BYTES);

impl LogRing {
    /// An empty ring keeping at most `max_lines` lines and `max_bytes` bytes.
    #[must_use]
    pub const fn with_limits(max_lines: usize, max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                lines: VecDeque::new(),
                bytes: 0,
            }),
            max_lines,
            max_bytes,
        }
    }

    /// Keep `line` (its trailing newline dropped), letting the oldest lines go past the limits.
    /// A line longer than the byte limit keeps its start.
    pub fn push(&self, line: &str) {
        let line = line.trim_end_matches(['\n', '\r']);
        let mut cut = line.len().min(self.max_bytes);
        while !line.is_char_boundary(cut) {
            cut -= 1;
        }
        let line = &line[..cut];
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.bytes += line.len();
        inner.lines.push_back(line.to_owned());
        while inner.lines.len() > self.max_lines || inner.bytes > self.max_bytes {
            let Some(old) = inner.lines.pop_front() else {
                break;
            };
            inner.bytes -= old.len();
        }
    }

    /// The lines kept, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|i| i.lines.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// How many lines are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.lock().map(|i| i.lines.len()).unwrap_or(0)
    }

    /// Whether no line is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::LogRing;

    #[test]
    fn the_ring_keeps_the_newest_lines_within_its_line_limit() {
        let ring = LogRing::with_limits(3, 1000);
        for i in 0..5 {
            ring.push(&format!("line {i}\n"));
        }
        assert_eq!(ring.lines(), ["line 2", "line 3", "line 4"]);
    }

    #[test]
    fn the_ring_keeps_the_newest_lines_within_its_byte_limit() {
        let ring = LogRing::with_limits(100, 10);
        ring.push("aaaa");
        ring.push("bbbb");
        ring.push("cccc");
        assert_eq!(ring.lines(), ["bbbb", "cccc"]);
    }

    #[test]
    fn a_line_longer_than_the_byte_limit_keeps_its_start_on_a_character_boundary() {
        let ring = LogRing::with_limits(10, 5);
        ring.push("abcdé\u{e9}fg");
        assert_eq!(ring.lines(), ["abcd"]);
    }
}
