//! Windows' calls: this process's times and memory counters, and the thread's execution state.
//! Native pointers never escape.

use std::ffi::c_void;

use crate::Usage;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(
        process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> i32;
    fn SetThreadExecutionState(flags: u32) -> u32;
}

/// A FILETIME span in seconds (100 ns ticks).
fn secs(t: FileTime) -> f64 {
    #[allow(clippy::cast_precision_loss)] // seconds, shown to two figures
    {
        ((u64::from(t.high) << 32) | u64::from(t.low)) as f64 / 1e7
    }
}

pub fn usage() -> Option<Usage> {
    let mut times = [FileTime::default(); 4];
    let mut mem = ProcessMemoryCounters {
        cb: u32::try_from(std::mem::size_of::<ProcessMemoryCounters>()).ok()?,
        ..ProcessMemoryCounters::default()
    };
    // SAFETY: the pseudo-handle needs no closing; the four times and the counters are complete
    // writable structures of the native layouts, written in place and not retained.
    let ok = unsafe {
        let me = GetCurrentProcess();
        let [creation, exit, kernel, user] = &mut times;
        GetProcessTimes(me, creation, exit, kernel, user) != 0
            && K32GetProcessMemoryInfo(me, &mut mem, mem.cb) != 0
    };
    ok.then(|| Usage {
        cpu_secs: secs(times[2]) + secs(times[3]),
        memory_bytes: mem.working_set_size as u64,
        energy_joules: None,
    })
}

/// Keep the system awake (the system flag, not the display's) from this thread, or stop.
/// Whether the system took it.
pub fn keep_system_awake(on: bool) -> bool {
    let flags = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: a flag word, no pointers.
    unsafe { SetThreadExecutionState(flags) != 0 }
}
