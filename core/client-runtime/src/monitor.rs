//! The Client Monitor: the client's own CPU, memory in use, graphics memory, frames and power,
//! sampled once a second from the reading the host installs ([`crate::monitor::install_reader`]),
//! kept for ten minutes and written to the log every minute.
//!
//! Power is the system's own energy count where the host has one (on a Mac, the per-process
//! figure Activity Monitor's Energy Impact is built on), and otherwise an estimate from CPU and GPU
//! time, which the figures say is one.

use std::collections::VecDeque;

/// What the host reads of its own process: totals since it started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// Processor time, user and system, in seconds.
    pub cpu_secs: f64,
    /// Memory in use, in bytes, as the system's own monitor counts it.
    pub memory_bytes: u64,
    /// Energy the system counts against the process, in joules; `None` where it counts none.
    pub energy_joules: Option<f64>,
}

static READER: std::sync::OnceLock<fn() -> Option<Reading>> = std::sync::OnceLock::new();

/// Install the host's reading of its own process. The first installation stands.
pub fn install_reader(f: fn() -> Option<Reading>) {
    let _ = READER.set(f);
}

/// The host's reading now; `None` before one is installed or when it fails.
#[must_use]
pub fn read() -> Option<Reading> {
    READER.get().and_then(|f| f())
}

/// Seconds between samples.
pub const SAMPLE_SECS: f64 = 1.0;

/// The samples kept: ten minutes.
pub const KEPT: usize = 600;

/// Samples between log lines: one minute.
pub const LOG_EVERY: u32 = 60;

/// The estimate's watts for one core kept busy.
pub const ESTIMATE_CORE_WATTS: f32 = 8.0;

/// The estimate's watts for the GPU kept busy.
pub const ESTIMATE_GPU_WATTS: f32 = 40.0;

/// Normal play's samples needed before Low-Power's power is compared with it.
pub const NORMAL_SAMPLES: u32 = 30;

/// One second of the client.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Processor time as a share of one core.
    pub cpu: f32,
    pub memory: u64,
    /// Graphics memory in use, bytes, where the device gives a figure.
    pub graphics: Option<u64>,
    /// Frames drawn.
    pub frames: u32,
    pub watts: f32,
    /// Whether `watts` is the estimate.
    pub estimated: bool,
    /// Whether Low-Power showed.
    pub low_power: bool,
}

/// The monitor's figures, as the card and the window show them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Figures {
    /// CPU as a share of one core, over the last second and over the samples kept.
    pub cpu_now: f32,
    pub cpu_kept: f32,
    /// How many seconds `cpu_kept` covers.
    pub kept_secs: u32,
    pub memory: u64,
    /// Graphics memory in use, bytes, where the device gives a figure.
    pub graphics: Option<u64>,
    /// The graphics memory Low-Power's rest gave back, bytes, until Low-Power ends.
    pub graphics_freed: Option<u64>,
    /// Frames drawn in the last second.
    pub frames: u32,
    /// Power over the last ten seconds.
    pub watts: f32,
    pub estimated: bool,
    /// Normal play's power in this run, once there is enough of it.
    pub normal_watts: Option<f32>,
    pub low_power: bool,
}

/// The monitor, held by the application and ticked once a frame.
#[derive(Debug, Default)]
pub struct Monitor {
    last: Option<(f64, Reading)>,
    frames: u32,
    gpu_secs: f64,
    samples: VecDeque<Sample>,
    normal: (f64, u32),
    since_log: u32,
    graphics_freed: Option<u64>,
    /// How many times the host's reading was taken.
    pub readings: u64,
}

impl Monitor {
    /// A frame ran: drawn or not, and its GPU time where the device times it.
    pub fn note_frame(&mut self, drawn: bool, gpu_ms: Option<f32>) {
        if drawn {
            self.frames += 1;
        }
        if let Some(ms) = gpu_ms {
            self.gpu_secs += f64::from(ms) / 1_000.0;
        }
    }

    /// Low-Power's rest took the graphics memory from `before` to `after`: kept as given back
    /// until [`Self::note_woke`], and the last sample made to show `after` at once.
    pub fn note_rest(&mut self, before: Option<u64>, after: Option<u64>) {
        let (Some(before), Some(after)) = (before, after) else {
            return;
        };
        self.graphics_freed = Some(before.saturating_sub(after)).filter(|b| *b >= 1 << 20);
        if let Some(last) = self.samples.back_mut() {
            last.graphics = Some(after);
        }
    }

    /// Low-Power ended, and the engine wakes with the next world drawn.
    pub fn note_woke(&mut self) {
        self.graphics_freed = None;
    }

    /// Take a sample if a second has passed since the last, at `now` seconds on the frame clock,
    /// asking `graphics` for the graphics memory only then. Answers the log line when a minute of
    /// samples is due.
    pub fn tick(
        &mut self,
        now: f64,
        low_power: bool,
        read: &mut dyn FnMut() -> Option<Reading>,
        graphics: &mut dyn FnMut() -> Option<u64>,
    ) -> Option<String> {
        if self.last.is_some_and(|(at, _)| now - at < SAMPLE_SECS) {
            return None;
        }
        self.readings += 1;
        let reading = read()?;
        let graphics = graphics();
        let Some((at, before)) = self.last.replace((now, reading)) else {
            self.frames = 0;
            self.gpu_secs = 0.0;
            return None;
        };
        let span = (now - at).max(1e-3);
        let gpu = self.gpu_secs / span;
        #[allow(clippy::cast_possible_truncation)] // shares and watts, shown to two figures
        let sample = {
            let cpu = ((reading.cpu_secs - before.cpu_secs) / span).max(0.0) as f32;
            let measured = reading
                .energy_joules
                .zip(before.energy_joules)
                .map(|(a, b)| ((a - b) / span).max(0.0) as f32);
            Sample {
                cpu,
                memory: reading.memory_bytes,
                graphics,
                frames: self.frames,
                watts: measured
                    .unwrap_or(cpu * ESTIMATE_CORE_WATTS + gpu as f32 * ESTIMATE_GPU_WATTS),
                estimated: measured.is_none(),
                low_power,
            }
        };
        self.frames = 0;
        self.gpu_secs = 0.0;
        self.push(sample);
        self.since_log += 1;
        if self.since_log >= LOG_EVERY {
            self.since_log = 0;
            return self.figures().map(|f| log_line(&f));
        }
        None
    }

    /// Keep a sample.
    pub fn push(&mut self, sample: Sample) {
        if !sample.low_power {
            self.normal.0 += f64::from(sample.watts);
            self.normal.1 += 1;
        }
        if self.samples.len() == KEPT {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    /// The samples kept, oldest first.
    #[must_use]
    pub fn samples(&self) -> &VecDeque<Sample> {
        &self.samples
    }

    /// The figures, once there is a sample.
    #[must_use]
    pub fn figures(&self) -> Option<Figures> {
        let last = self.samples.back()?;
        #[allow(clippy::cast_precision_loss)] // at most 600 samples
        let mean = |f: &dyn Fn(&Sample) -> f32, n: usize| -> f32 {
            let n = n.min(self.samples.len()).max(1);
            self.samples.iter().rev().take(n).map(f).sum::<f32>() / n as f32
        };
        #[allow(clippy::cast_possible_truncation)] // a power figure
        let normal_watts = (self.normal.1 >= NORMAL_SAMPLES)
            .then(|| (self.normal.0 / f64::from(self.normal.1)) as f32);
        Some(Figures {
            cpu_now: last.cpu,
            cpu_kept: mean(&|s| s.cpu, KEPT),
            kept_secs: u32::try_from(self.samples.len()).unwrap_or(u32::MAX),
            memory: last.memory,
            graphics: last.graphics,
            graphics_freed: self.graphics_freed,
            frames: last.frames,
            watts: mean(&|s| s.watts, 10),
            estimated: last.estimated,
            normal_watts,
            low_power: last.low_power,
        })
    }
}

/// A share of one core in words: "9%", or "less than 1%".
#[must_use]
pub fn percent(share: f32) -> String {
    let p = share * 100.0;
    if p < 0.5 {
        "less than 1%".to_owned()
    } else {
        format!("{p:.0}%")
    }
}

/// A count from one to ten as a word, and a larger one in figures.
#[must_use]
pub fn count_word(n: u32) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(n as usize)
        .map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

/// The CPU line: "9% of one core now, 8% over ten minutes".
#[must_use]
pub fn cpu_words(f: &Figures) -> String {
    let now = format!("{} of one core now", percent(f.cpu_now));
    let minutes = f.kept_secs / 60;
    match minutes {
        0 => now,
        1 => format!("{now}, {} over the last minute", percent(f.cpu_kept)),
        m => format!(
            "{now}, {} over {} minutes",
            percent(f.cpu_kept),
            count_word(m)
        ),
    }
}

/// The CPU figure alone, for the card: "2% of one core".
#[must_use]
pub fn cpu_short(f: &Figures) -> String {
    format!("{} of one core", percent(f.cpu_now))
}

/// Memory as a plain number: "880 MB" or "1.4 GB".
#[must_use]
pub fn memory_words(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    #[allow(clippy::cast_precision_loss)] // shown to one decimal
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", (bytes + MB / 2) / MB)
    }
}

/// The graphics memory line, where the device gives a figure: "431 MB", and after Low-Power's
/// rest "431 MB, 1.2 GB freed".
#[must_use]
pub fn graphics_words(f: &Figures) -> Option<String> {
    let used = memory_words(f.graphics?);
    Some(match f.graphics_freed {
        Some(freed) => format!("{used}, {} freed", memory_words(freed)),
        None => used,
    })
}

/// The frames line: "2 each second".
#[must_use]
pub fn frames_words(frames: u32) -> String {
    format!("{frames} each second")
}

/// Power as a word, from its watts.
#[must_use]
pub fn power_level(watts: f32) -> &'static str {
    match watts {
        w if w < 0.05 => "Very low",
        w if w < 0.3 => "Low",
        w if w < 1.5 => "Moderate",
        w if w < 5.0 => "High",
        _ => "Very high",
    }
}

/// How `watts` compares with normal play's: "about a tenth of normal play".
#[must_use]
pub fn compared_with_normal(watts: f32, normal: f32) -> String {
    if normal <= 0.0 {
        return String::new();
    }
    let r = watts / normal;
    if r >= 1.5 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a small positive ratio
        let times = r.round() as u32;
        return format!("about {} times normal play", count_word(times));
    }
    if r >= 0.75 {
        return "about the same as normal play".to_owned();
    }
    if r < 1.0 / 30.0 {
        return "less than a twentieth of normal play".to_owned();
    }
    const PARTS: [(f32, &str); 6] = [
        (2.0, "half"),
        (3.0, "a third"),
        (4.0, "a quarter"),
        (5.0, "a fifth"),
        (10.0, "a tenth"),
        (20.0, "a twentieth"),
    ];
    let over = 1.0 / r;
    let (_, word) = PARTS
        .iter()
        .min_by(|a, b| {
            let off = |part: f32| (part / over).max(over / part);
            off(a.0).total_cmp(&off(b.0))
        })
        .copied()
        .unwrap_or((2.0, "half"));
    format!("about {word} of normal play")
}

/// The power line: "Low", and in Low-Power "Low, about a tenth of normal play".
#[must_use]
pub fn power_words(f: &Figures) -> String {
    let level = power_level(f.watts);
    match f.normal_watts.filter(|_| f.low_power) {
        Some(normal) => format!("{level}, {}", compared_with_normal(f.watts, normal)),
        None => level.to_owned(),
    }
}

/// The power row's name: an estimate says so.
#[must_use]
pub const fn power_label(f: &Figures) -> &'static str {
    if f.estimated {
        "Estimated Power"
    } else {
        "Power"
    }
}

/// The minute's line in the log, for the developer and a morning report.
#[must_use]
pub fn log_line(f: &Figures) -> String {
    let normal = f
        .normal_watts
        .map_or_else(String::new, |n| format!(", normal play {n:.3} W"));
    let graphics = f
        .graphics
        .map_or_else(String::new, |g| format!("; graphics memory {} MB", g >> 20));
    format!(
        "client monitor: cpu {:.1}% of one core now, {:.1}% over {} s; memory {} MB{}; frames {} a second; power {:.3} W {}{}; low-power {}",
        f.cpu_now * 100.0,
        f.cpu_kept * 100.0,
        f.kept_secs,
        f.memory >> 20,
        graphics,
        f.frames,
        f.watts,
        if f.estimated { "estimated" } else { "measured" },
        normal,
        if f.low_power { "on" } else { "off" },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(cpu: f64, mem_mb: u64, joules: Option<f64>) -> Reading {
        Reading {
            cpu_secs: cpu,
            memory_bytes: mem_mb << 20,
            energy_joules: joules,
        }
    }

    /// A frame clock at 60 frames a second for ten minutes and a second reads the process once a
    /// second, keeps ten minutes of samples and writes a line each minute.
    #[test]
    fn the_monitor_reads_the_process_once_a_second() {
        let mut m = Monitor::default();
        let mut reads = 0;
        let mut graphics_reads = 0;
        let mut lines = 0;
        for i in 0..36_060_u32 {
            let now = f64::from(i) / 60.0;
            m.note_frame(true, None);
            if m.tick(
                now,
                false,
                &mut || {
                    reads += 1;
                    Some(reading(now * 0.3, 900, Some(now * 2.0)))
                },
                &mut || {
                    graphics_reads += 1;
                    Some(1_600 << 20)
                },
            )
            .is_some()
            {
                lines += 1;
            }
        }
        assert!((601..=602).contains(&reads), "{reads} reads");
        assert_eq!(
            graphics_reads, reads,
            "graphics memory is asked with each reading"
        );
        assert_eq!(m.readings, reads);
        assert_eq!(m.samples().len(), KEPT);
        assert_eq!(lines, 10, "a log line each minute");
        let f = m.figures().unwrap();
        assert!((f.cpu_now - 0.3).abs() < 0.01, "{f:?}");
        assert!((59..=61).contains(&f.frames), "{f:?}");
        assert!((f.watts - 2.0).abs() < 0.05, "{f:?}");
        assert!(!f.estimated);
        assert_eq!(f.graphics, Some(1_600 << 20));
        assert!(
            log_line(&f).contains("; graphics memory 1600 MB;"),
            "{}",
            log_line(&f)
        );
    }

    /// One reading costs a call to the host; a real one is measured in the host's own tests.
    #[test]
    fn a_reading_that_fails_leaves_the_figures_as_they_were() {
        let mut m = Monitor::default();
        assert!(m.tick(0.0, false, &mut || None, &mut || None).is_none());
        assert!(m.figures().is_none());
        m.tick(
            1.0,
            false,
            &mut || Some(reading(0.0, 500, None)),
            &mut || None,
        );
        m.tick(
            2.0,
            false,
            &mut || Some(reading(0.25, 500, None)),
            &mut || None,
        );
        let before = m.figures().unwrap();
        m.tick(3.0, false, &mut || None, &mut || None);
        assert_eq!(m.figures(), Some(before));
    }

    /// With no energy count, power is the estimate from CPU and GPU time, and says so.
    #[test]
    fn without_an_energy_count_power_is_an_estimate_and_says_so() {
        let mut m = Monitor::default();
        m.tick(
            0.0,
            false,
            &mut || Some(reading(0.0, 500, None)),
            &mut || None,
        );
        for _ in 0..10 {
            m.note_frame(true, Some(25.0));
        }
        m.tick(
            1.0,
            false,
            &mut || Some(reading(0.5, 500, None)),
            &mut || None,
        );
        let f = m.figures().unwrap();
        assert!(f.estimated);
        let want = 0.5 * ESTIMATE_CORE_WATTS + 0.25 * ESTIMATE_GPU_WATTS;
        assert!((f.watts - want).abs() < 0.01, "{} vs {want}", f.watts);
        assert_eq!(power_label(&f), "Estimated Power");
    }

    /// The figures in words, from samples recorded off this client: a town at full speed, then
    /// Low-Power with a buff bot.
    #[test]
    fn the_figures_read_as_plain_words() {
        let mut m = Monitor::default();
        // Normal play, from a recorded run: 31% of a core, 1.4 GB, 60 frames, 2.4 W.
        for _ in 0..120 {
            m.push(Sample {
                cpu: 0.31,
                memory: 1_503_238_553,
                graphics: None,
                frames: 60,
                watts: 2.4,
                estimated: false,
                low_power: false,
            });
        }
        let f = m.figures().unwrap();
        assert_eq!(cpu_words(&f), "31% of one core now, 31% over two minutes");
        assert_eq!(memory_words(f.memory), "1.4 GB");
        assert_eq!(frames_words(f.frames), "60 each second");
        assert_eq!(power_words(&f), "High");
        // Low-Power: 2% of a core, 610 MB, the card once a second, a tenth of the power.
        for _ in 0..480 {
            m.push(Sample {
                cpu: 0.02,
                memory: 610 << 20,
                graphics: None,
                frames: 1,
                watts: 0.24,
                estimated: false,
                low_power: true,
            });
        }
        let f = m.figures().unwrap();
        assert_eq!(f.kept_secs, 600);
        assert!((f.cpu_kept - (0.31 * 120.0 + 0.02 * 480.0) / 600.0).abs() < 1e-4);
        assert_eq!(cpu_words(&f), "2% of one core now, 8% over ten minutes");
        assert_eq!(cpu_short(&f), "2% of one core");
        assert_eq!(memory_words(f.memory), "610 MB");
        assert_eq!(frames_words(f.frames), "1 each second");
        assert_eq!(power_words(&f), "Low, about a tenth of normal play");
        assert_eq!(power_label(&f), "Power");
        assert!(log_line(&f).contains("low-power on"), "{}", log_line(&f));
    }

    /// The graphics memory reads as a figure, and after Low-Power's rest says what it freed until
    /// Low-Power ends; with no device figure there is no line.
    #[test]
    fn graphics_memory_says_what_the_rest_freed_until_low_power_ends() {
        let mut m = Monitor::default();
        let mut used = 1_620_u64 << 20;
        for t in 0..3 {
            m.tick(
                f64::from(t),
                true,
                &mut || Some(reading(0.0, 900, None)),
                &mut || Some(used),
            );
        }
        assert_eq!(
            graphics_words(&m.figures().unwrap()).as_deref(),
            Some("1.6 GB")
        );
        used = 431 << 20;
        m.note_rest(Some(1_620 << 20), Some(used));
        let f = m.figures().unwrap();
        assert_eq!(f.graphics, Some(431 << 20), "shown at once");
        assert_eq!(graphics_words(&f).as_deref(), Some("431 MB, 1.2 GB freed"));
        m.tick(
            3.0,
            true,
            &mut || Some(reading(0.0, 900, None)),
            &mut || Some(used),
        );
        assert_eq!(
            graphics_words(&m.figures().unwrap()).as_deref(),
            Some("431 MB, 1.2 GB freed")
        );
        m.note_woke();
        assert_eq!(
            graphics_words(&m.figures().unwrap()).as_deref(),
            Some("431 MB")
        );
        // A rest that freed nothing says nothing of it.
        m.note_rest(Some(used), Some(used));
        assert_eq!(m.figures().unwrap().graphics_freed, None);
        m.tick(
            4.0,
            true,
            &mut || Some(reading(0.0, 900, None)),
            &mut || None,
        );
        assert_eq!(graphics_words(&m.figures().unwrap()), None);
    }

    #[test]
    fn small_shares_and_one_minute_read_plainly() {
        let f = Figures {
            cpu_now: 0.001,
            cpu_kept: 0.004,
            kept_secs: 75,
            memory: 300 << 20,
            graphics: None,
            graphics_freed: None,
            frames: 2,
            watts: 0.01,
            estimated: false,
            normal_watts: Some(3.0),
            low_power: true,
        };
        assert_eq!(
            cpu_words(&f),
            "less than 1% of one core now, less than 1% over the last minute"
        );
        assert_eq!(
            power_words(&f),
            "Very low, less than a twentieth of normal play"
        );
        assert_eq!(
            cpu_words(&Figures { kept_secs: 30, ..f }),
            "less than 1% of one core now"
        );
        for (watts, said) in [
            (3.0, "about the same as normal play"),
            (1.5, "about half of normal play"),
            (0.75, "about a quarter of normal play"),
            (0.3, "about a tenth of normal play"),
            (9.0, "about three times normal play"),
        ] {
            assert_eq!(compared_with_normal(watts, 3.0), said, "{watts}");
        }
        assert_eq!(memory_words(1 << 30), "1.0 GB");
        assert_eq!(memory_words(612 << 20), "612 MB");
    }
}
