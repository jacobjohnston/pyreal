//! Keeping the computer awake while automation runs, and letting the screen sleep: the host's
//! system calls behind [`crate::platform::keep_awake::KeepAwake`], and
//! [`crate::platform::keep_awake::KeptAwake`], which takes them as automation starts and
//! gives them back the moment it stops.

/// The system's hold on sleep. On a Mac, an activity that keeps App Nap and timer coalescing from
/// slowing the client and allows idle sleep, plus an idle-sleep assertion while on mains power; on Windows, the
/// system flag of `SetThreadExecutionState`. Neither keeps the display on.
pub trait KeepAwake: std::fmt::Debug {
    /// Take the hold.
    fn hold(&mut self);
    /// Give it back.
    fn release(&mut self);
    /// Follow the power source while held, about once a minute: the idle-sleep assertion is
    /// taken only on mains power.
    fn refresh(&mut self) {}
}

/// No hold: a headless run, or a host with none.
#[derive(Debug, Default)]
pub struct NoKeepAwake;

impl KeepAwake for NoKeepAwake {
    fn hold(&mut self) {}
    fn release(&mut self) {}
}

static FACTORY: std::sync::OnceLock<fn() -> Box<dyn KeepAwake>> = std::sync::OnceLock::new();

/// Install the host's hold. The first installation stands.
pub fn install(f: fn() -> Box<dyn KeepAwake>) {
    let _ = FACTORY.set(f);
}

/// The host's hold, or none.
#[must_use]
pub fn system() -> Box<dyn KeepAwake> {
    FACTORY
        .get()
        .map_or_else(|| Box::new(NoKeepAwake) as Box<dyn KeepAwake>, |f| f())
}

/// Seconds between refreshes while held.
pub const REFRESH_SECS: f64 = 60.0;

/// The hold, taken while automation runs.
#[derive(Debug)]
pub struct KeptAwake {
    system: Box<dyn KeepAwake>,
    held: bool,
    refreshed_at: f64,
}

impl Default for KeptAwake {
    fn default() -> Self {
        Self::new(system())
    }
}

impl KeptAwake {
    #[must_use]
    pub fn new(system: Box<dyn KeepAwake>) -> Self {
        Self {
            system,
            held: false,
            refreshed_at: 0.0,
        }
    }

    /// Whether the hold is taken.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.held
    }

    /// Hold while `running`, at `now` seconds: taken as it starts, refreshed once a minute, given
    /// back the moment it stops.
    pub fn follow(&mut self, running: bool, now: f64) {
        match (running, self.held) {
            (true, false) => {
                self.system.hold();
                self.held = true;
                self.refreshed_at = now;
            }
            (false, true) => {
                self.system.release();
                self.held = false;
            }
            (true, true) if now - self.refreshed_at >= REFRESH_SECS => {
                self.system.refresh();
                self.refreshed_at = now;
            }
            _ => {}
        }
    }
}

impl Drop for KeptAwake {
    fn drop(&mut self) {
        if self.held {
            self.system.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default, Clone)]
    struct Calls(Arc<Mutex<Vec<&'static str>>>);

    impl KeepAwake for Calls {
        fn hold(&mut self) {
            self.0.lock().unwrap().push("hold");
        }
        fn release(&mut self) {
            self.0.lock().unwrap().push("release");
        }
        fn refresh(&mut self) {
            self.0.lock().unwrap().push("refresh");
        }
    }

    /// Taken once as automation starts, refreshed once a minute, given back at once as it stops,
    /// and given back when the client ends with it held.
    #[test]
    fn the_hold_is_taken_as_automation_starts_and_given_back_as_it_stops() {
        let calls = Calls::default();
        let mut kept = KeptAwake::new(Box::new(calls.clone()));
        kept.follow(false, 0.0);
        assert!(calls.0.lock().unwrap().is_empty());
        for i in 0..=150 {
            kept.follow(true, 1.0 + f64::from(i));
        }
        assert!(kept.held());
        kept.follow(false, 152.0);
        assert!(!kept.held());
        kept.follow(false, 153.0);
        assert_eq!(
            *calls.0.lock().unwrap(),
            ["hold", "refresh", "refresh", "release"]
        );
        kept.follow(true, 200.0);
        drop(kept);
        assert_eq!(
            calls
                .0
                .lock()
                .unwrap()
                .iter()
                .rev()
                .take(2)
                .collect::<Vec<_>>(),
            [&"release", &"hold"]
        );
    }
}
