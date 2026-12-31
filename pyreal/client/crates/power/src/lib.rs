//! The client's own CPU time, memory and energy, and the hold on sleep while automation runs,
//! kept in their own crate because they need system calls. The Client Monitor reads the first and
//! Low-Power Mode takes the second. [`turn`] is a turn of the host's frame loop.
//!
//! **Depends on** no other workspace crate (`objc2` on the Mac). **Used by** the desktop host
//! (`pyreal-desktop`), which installs both in the client runtime and runs its frames as turns.
//!
//! **Must never** read another process or keep the display awake. Unsafe calls are confined to one
//! module per system: the Mac's `proc_pid_rusage`, IOKit power assertion and power source query;
//! Windows' process times, memory counters and `SetThreadExecutionState`. Linux reads `/proc` and
//! has no hold.
//!
//! On a Mac the energy is `ri_energy_nj` of `proc_pid_rusage(getpid(), RUSAGE_INFO_V6)`, the
//! same count as `task_info`'s `TASK_POWER_INFO_V2` `task_energy`: the processor energy Activity
//! Monitor's Energy Impact is built on. A process reads its own with no permission asked.

#![deny(unsafe_code)]

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

#[cfg(target_os = "linux")]
mod linux;

/// What the process has used since it started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    /// Processor time, user and system, in seconds.
    pub cpu_secs: f64,
    /// Memory in use, in bytes, as the system's own monitor counts it: the physical footprint on
    /// a Mac, the working set on Windows, the resident set on Linux.
    pub memory_bytes: u64,
    /// Energy counted against the process, in joules, where the system counts it (a Mac with
    /// Apple silicon).
    pub energy_joules: Option<f64>,
}

/// Where the process's memory is, as far as the system tells its kinds apart, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryKinds {
    /// All of it, as [`Usage::memory_bytes`], and the most it has been.
    pub total: u64,
    pub peak: u64,
    /// The heap's blocks in use, and how many there are.
    pub heap_used: u64,
    pub heap_blocks: u64,
    /// What the heap holds beyond those: freed and not yet given back.
    pub heap_free: u64,
    /// The graphics memory the system counts as the process's: the device's figure, and what the
    /// driver holds beyond it.
    pub graphics: u64,
}

/// Where this process's memory is now; `None` where the system does not say (all but a Mac).
#[must_use]
pub fn memory_kinds() -> Option<MemoryKinds> {
    #[cfg(target_os = "macos")]
    {
        mac::memory_kinds()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Runs one turn of the host's loop and gives back what the system's own calls left for the end of
/// it: the Mac's autoreleased objects, which a loop of our own would otherwise keep for good.
/// Elsewhere it only runs `f`.
pub fn turn<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "macos")]
    {
        objc2::rc::autoreleasepool(|_| f())
    }
    #[cfg(not(target_os = "macos"))]
    {
        f()
    }
}

/// This process's usage now; `None` where the system would not answer.
#[must_use]
pub fn usage() -> Option<Usage> {
    #[cfg(target_os = "macos")]
    {
        mac::usage()
    }
    #[cfg(windows)]
    {
        windows::usage()
    }
    #[cfg(target_os = "linux")]
    {
        linux::usage()
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        None
    }
}

/// The hold on sleep: the computer stays awake, the screen may sleep.
///
/// On a Mac an activity "user initiated, allowing idle system sleep" and latency critical, which
/// keeps App Nap and timer coalescing from slowing the client, and while on mains power an assertion that prevents idle system sleep. On
/// Windows `SetThreadExecutionState` with the system flag and not the display flag, from the
/// thread that holds it. Elsewhere nothing.
#[derive(Debug, Default)]
pub struct SleepHold {
    #[cfg(target_os = "macos")]
    mac: mac::Hold,
    #[cfg(windows)]
    held: bool,
}

impl SleepHold {
    /// Take the hold; taken already, nothing changes.
    pub fn hold(&mut self) {
        #[cfg(target_os = "macos")]
        self.mac.hold();
        #[cfg(windows)]
        {
            self.held = windows::keep_system_awake(true) || self.held;
        }
    }

    /// Give it back; not held, nothing changes.
    pub fn release(&mut self) {
        #[cfg(target_os = "macos")]
        self.mac.release();
        #[cfg(windows)]
        if self.held {
            windows::keep_system_awake(false);
            self.held = false;
        }
    }

    /// Follow the power source while held: the Mac's idle-sleep assertion is taken on mains
    /// power and given back on battery.
    pub fn refresh(&mut self) {
        #[cfg(target_os = "macos")]
        self.mac.refresh();
    }

    /// What is held now, for the log and the tests: the activity, the idle-sleep assertion, the
    /// execution state.
    #[must_use]
    pub fn holding(&self) -> Holding {
        #[cfg(target_os = "macos")]
        {
            self.mac.holding()
        }
        #[cfg(windows)]
        {
            Holding {
                execution_state: self.held,
                ..Holding::default()
            }
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            Holding::default()
        }
    }
}

impl Drop for SleepHold {
    fn drop(&mut self) {
        self.release();
    }
}

/// What a [`SleepHold`] holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Holding {
    /// The Mac's activity.
    pub activity: bool,
    /// The Mac's assertion that prevents idle system sleep, on mains power only.
    pub idle_sleep_assertion: bool,
    /// Windows' execution state with the system flag.
    pub execution_state: bool,
}

/// Whether the computer runs on mains power; `None` where the system does not say.
#[must_use]
pub fn on_mains_power() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        mac::on_mains_power()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
