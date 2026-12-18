//! The run's one clock: the client's time is the step count, and nothing waits.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use pyreal_client_runtime::app::Platform;
use pyreal_client_runtime::platform::clock::{Clock, Pacer};

/// 2026-01-01 00:00 UTC, where the server's virtual clock starts too.
pub const START_UNIX: u64 = 1_767_225_600;
pub const START_UNIX_MS: u64 = START_UNIX * 1000;

/// The run's time in seconds, which the loop sets before each frame.
#[derive(Debug, Clone, Default)]
pub struct SharedTime(Rc<Cell<f64>>);

impl SharedTime {
    pub fn set(&self, t: f64) {
        self.0.set(t);
    }

    #[must_use]
    pub fn get(&self) -> f64 {
        self.0.get()
    }
}

/// The client's clock on the run's time: its monotonic reading is the time the loop set, its
/// wall clock that time after [`START_UNIX`], in UTC.
#[derive(Debug)]
struct VirtualClock(SharedTime);

impl Clock for VirtualClock {
    fn monotonic_secs(&self) -> f64 {
        self.0.get()
    }

    fn tick_ms(&self) -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: the deliberate 32-bit wrap `timeGetTime` has.
        {
            (self.0.get() * 1000.0) as u64 as u32
        }
    }

    fn unix_time(&self) -> Option<Duration> {
        Some(Duration::from_secs(START_UNIX) + Duration::from_secs_f64(self.0.get().max(0.0)))
    }

    fn utc_offset_secs(&self, _at: i64) -> i32 {
        0
    }
}

/// No frame waits.
#[derive(Debug)]
struct NoPacer;

impl Pacer for NoPacer {
    fn frame_sleep(&mut self, _is_active_app: bool) -> u32 {
        0
    }
}

/// No window, the run's clock and no pacing.
#[must_use]
pub fn platform(time: &SharedTime) -> Platform {
    Platform {
        window: Box::new(pyreal_client_runtime::platform::window::NullWindow::new(
            800, 600,
        )),
        clock: Box::new(VirtualClock(time.clone())),
        pacer: Box::new(NoPacer),
        dialog: Box::new(pyreal_client_runtime::platform::dialog::NoDialog),
    }
}
