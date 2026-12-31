//! What the log holds to read a crash afterwards: a header at the start (the build, the system,
//! the graphics device and its driver, the graphics settings), a line a minute while the game
//! runs (frame and GPU times, what is loaded, memory, where the player is), and the run's events
//! in [`pyreal_scene::trail`] (entering and leaving the world, the landblock, the window, the
//! settings), logged with a device loss or an error that ends the run.
//!
//! Nothing here names the account, the character or the world, as a kept log may be shared.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::app::App;

/// How often the minute line is written.
pub const BEAT: Duration = Duration::from_secs(60);
/// How often the events are looked for.
const WATCH: Duration = Duration::from_secs(1);

/// The header's lines as logged, kept for bug reports once they leave the log's last lines.
static HEADER: OnceLock<Vec<String>> = OnceLock::new();

/// The header's lines, or none before the first frame.
pub fn header() -> &'static [String] {
    HEADER.get().map_or(&[], Vec::as_slice)
}

/// What the last look saw.
#[derive(Debug, Clone, Default, PartialEq)]
struct Seen {
    in_world: bool,
    phase: String,
    block: Option<u16>,
    window: (u32, u32),
    settings: Vec<(String, String)>,
}

/// The frame times of a stretch of frames, ms.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Times {
    pub frames: usize,
    pub period_median: f64,
    pub period_worst: f64,
    pub gpu_median: f64,
    pub gpu_worst: f64,
}

/// The medians and worsts of `rows` (each frame's period and GPU time, ms; a GPU time of 0 is
/// one not read).
#[must_use]
pub fn times(rows: &[(f64, f64)]) -> Times {
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let worst = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
    let period: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let gpu: Vec<f64> = rows.iter().map(|r| r.1).filter(|g| *g > 0.0).collect();
    Times {
        frames: rows.len(),
        period_worst: worst(&period),
        gpu_worst: worst(&gpu),
        period_median: median(period),
        gpu_median: median(gpu),
    }
}

/// The settings in `now` that differ from `before`, as `name: old to new`.
#[must_use]
pub fn changed_settings(before: &[(String, String)], now: &[(String, String)]) -> Vec<String> {
    now.iter()
        .filter_map(|(name, value)| {
            let old = before.iter().find(|(n, _)| n == name).map(|(_, v)| v);
            (old != Some(value))
                .then(|| format!("{name}: {} to {value}", old.map_or("unset", String::as_str)))
        })
        .collect()
}

/// The graphics settings bug reports name, as text.
fn settings() -> Vec<(String, String)> {
    crate::bug_report::settings()
        .into_iter()
        .map(|(n, v)| (n, v.as_str().map_or_else(|| v.to_string(), str::to_owned)))
        .collect()
}

fn megabytes(bytes: u64) -> u64 {
    bytes >> 20
}

/// The header, the minute line and the events, stepped once a frame.
#[derive(Debug)]
pub struct Diagnostics {
    header: bool,
    beat_at: Instant,
    beats: u32,
    /// The frame-time row the next minute line starts at.
    beat_from: usize,
    watched_at: Option<Instant>,
    seen: Seen,
    memory: crate::memory_report::MemoryWatch,
}

impl Default for Diagnostics {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            header: false,
            beat_at: now,
            beats: 0,
            beat_from: 0,
            watched_at: None,
            seen: Seen::default(),
            memory: crate::memory_report::MemoryWatch::default(),
        }
    }
}

impl Diagnostics {
    /// The header on the first call, the events each second and the minute line each minute.
    pub fn step(&mut self, app: &App) {
        if !self.header {
            self.header = true;
            self.log_header(app);
        }
        if self.watched_at.is_none_or(|t| t.elapsed() >= WATCH) {
            self.watched_at = Some(Instant::now());
            self.watch(app);
        }
        self.memory.step(app);
        if self.beat_at.elapsed() >= BEAT {
            self.beat_at = Instant::now();
            self.beats += 1;
            self.log_beat(app);
        }
    }

    fn log_header(&self, app: &App) {
        let r = app.renderer();
        let system = format!(
            "pyreal {} ({}) on {}; graphics {} through {}, driver {}; ray queries {}",
            env!("CARGO_PKG_VERSION"),
            option_env!("PYREAL_BUILD_COMMIT").unwrap_or("unknown"),
            crate::bug_report::os_name(),
            r.adapter_name(),
            r.backend(),
            Some(r.driver())
                .filter(|d| !d.is_empty())
                .as_deref()
                .unwrap_or("unknown"),
            if r.engine.gpu.rays() { "on" } else { "off" },
        );
        // Called on the main thread after start-up: the deepest the start went.
        let system = match pyreal_console::stack_use() {
            Some((used, size)) => {
                if used > size / 2 {
                    tracing::warn!(
                        "start-up used {} KiB of the main thread's {} KiB stack",
                        used / 1024,
                        size / 1024
                    );
                }
                format!(
                    "{system}; main stack {} of {} KiB used",
                    used / 1024,
                    size / 1024
                )
            }
            None => system,
        };
        let s: Vec<String> = settings().iter().map(|(n, v)| format!("{n}={v}")).collect();
        let graphics = format!("graphics settings: {}", s.join(", "));
        tracing::info!("{system}");
        tracing::info!("{graphics}");
        let _ = HEADER.set(vec![system, graphics]);
        pyreal_desktop::crashlog::append::<crate::Pyreal>("STAGE", "started");
        pyreal_scene::trail::note("started");
    }

    fn watch(&mut self, app: &App) {
        let hs = app.host_state();
        let report = hs.in_world.then(|| app.visual_report(app.shell()));
        let now = Seen {
            in_world: hs.in_world,
            phase: format!("{:?}", hs.phase),
            block: report
                .as_ref()
                .and_then(|r| r.loc.as_ref())
                .map(|p| p.cell.landblock().0),
            window: app.renderer().size(),
            settings: settings(),
        };
        let was = std::mem::replace(&mut self.seen, now.clone());
        if was.in_world != now.in_world {
            pyreal_scene::trail::note(if now.in_world {
                "entered the world"
            } else {
                "left the world"
            });
        }
        if was.phase != now.phase {
            pyreal_scene::trail::note(format!("phase {}", now.phase));
        }
        if was.block != now.block {
            if let Some(b) = now.block {
                pyreal_scene::trail::note(format!("landblock 0x{b:04X}"));
            }
        }
        if was.window != now.window {
            pyreal_scene::trail::note(format!("window {}x{}", now.window.0, now.window.1));
        }
        // The first look's settings are the header's.
        if !was.settings.is_empty() {
            for change in changed_settings(&was.settings, &now.settings) {
                tracing::info!("setting {change}");
                pyreal_scene::trail::note(format!("setting {change}"));
            }
        }
    }

    fn log_beat(&mut self, app: &App) {
        let r = app.renderer();
        let t = times(r.times.rows_since(self.beat_from));
        self.beat_from = r.times.recorded();
        let counts = r.engine.scene.counts();
        let memory = pyreal_client_runtime::monitor::read().map_or_else(
            || "unknown".into(),
            |m| format!("{} MB", megabytes(m.memory_bytes)),
        );
        let gpu_memory = r.gpu_memory().map_or_else(
            || "unknown".into(),
            |(used, held)| format!("{} of {} MB", megabytes(used), megabytes(held)),
        );
        let place = if self.seen.in_world {
            app.visual_report(app.shell()).line()
        } else {
            format!("not in the world ({})", self.seen.phase)
        };
        tracing::info!(
            "minute {}: {} frames, period {:.1} ms median {:.0} worst, GPU {:.1} ms median {:.0} \
             worst; drawn at {}x{} for {}x{}; {} instances, {} meshes, {} vertices, {} indices, \
             {} textures ({} MB), {} materials, {} ray instances; memory {memory}, GPU memory \
             {gpu_memory}; {place}",
            self.beats,
            t.frames,
            t.period_median,
            t.period_worst,
            t.gpu_median,
            t.gpu_worst,
            r.engine.renderer.internal.0,
            r.engine.renderer.internal.1,
            r.engine.renderer.output_size.0,
            r.engine.renderer.output_size.1,
            counts.instances,
            counts.meshes,
            counts.vertices_used,
            counts.indices_used,
            r.engine.materials.live_textures(),
            megabytes(r.engine.materials.texture_bytes()),
            r.engine.materials.live_materials(),
            r.engine.renderer.rays.instances,
        );
    }
}

/// Logs the run's events, for an error that ends the run.
pub fn log_trail() {
    if let Some(t) = pyreal_scene::trail::block() {
        tracing::error!("{t}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_of_frames_gives_its_medians_and_worsts() {
        let rows = [(16.0, 4.0), (17.0, 0.0), (40.0, 30.0), (16.5, 5.0)];
        let t = times(&rows);
        assert_eq!(t.frames, 4);
        assert!((t.period_median - 17.0).abs() < 1e-9);
        assert!((t.period_worst - 40.0).abs() < 1e-9);
        // A GPU time not read is left out.
        assert!((t.gpu_median - 5.0).abs() < 1e-9);
        assert!((t.gpu_worst - 30.0).abs() < 1e-9);
        assert_eq!(times(&[]), Times::default());
    }

    #[test]
    fn a_changed_setting_names_its_old_and_new_values() {
        let s = |v: &[(&str, &str)]| -> Vec<(String, String)> {
            v.iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                .collect()
        };
        let before = s(&[("Fidelity.Shadows", "True"), ("Fidelity.Hdr", "True")]);
        let now = s(&[
            ("Fidelity.Shadows", "False"),
            ("Fidelity.Hdr", "True"),
            ("Fidelity.GodRays", "Low"),
        ]);
        assert_eq!(
            changed_settings(&before, &now),
            [
                "Fidelity.Shadows: True to False",
                "Fidelity.GodRays: unset to Low"
            ]
        );
    }
}
