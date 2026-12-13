//! The Mac's calls: `proc_pid_rusage` for this process, the power source, an IOKit assertion
//! against idle sleep and the `NSProcessInfo` activity. Native pointers never escape.

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

const RUSAGE_INFO_V4: i32 = 4;
const RUSAGE_INFO_V6: i32 = 6;
/// `struct rusage_info_v6`: a 16-byte UUID and 56 counters.
const V6_COUNTERS: usize = 56;
const USER_TIME: usize = 0;
const SYSTEM_TIME: usize = 1;
const PHYS_FOOTPRINT: usize = 7;
const ENERGY_NJ: usize = 40;

#[repr(C)]
struct RusageInfo {
    uuid: [u8; 16],
    counters: [u64; V6_COUNTERS],
}

#[repr(C)]
#[derive(Default)]
struct Timebase {
    numer: u32,
    denom: u32,
}

const IOPM_ASSERTION_LEVEL_ON: u32 = 255;

#[link(name = "proc")]
extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfo) -> i32;
}

extern "C" {
    fn getpid() -> i32;
    fn mach_timebase_info(info: *mut Timebase) -> i32;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: *const c_void,
        level: u32,
        name: *const c_void,
        id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> *const c_void;
    fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Nanoseconds in one of the counters' ticks, as `numer / denom`.
fn timebase() -> (f64, f64) {
    let mut t = Timebase::default();
    // SAFETY: `t` is a complete writable structure of the native layout; it is not retained.
    let ok = unsafe { mach_timebase_info(&mut t) } == 0 && t.denom != 0;
    if ok {
        (f64::from(t.numer), f64::from(t.denom))
    } else {
        (1.0, 1.0)
    }
}

pub fn usage() -> Option<Usage> {
    let mut info = RusageInfo {
        uuid: [0; 16],
        counters: [0; V6_COUNTERS],
    };
    // SAFETY: `info` is as large as the v6 structure, the largest flavour asked for, and is
    // written in place; the system keeps no pointer to it. A system without v6 is asked for v4,
    // a prefix of it.
    let pid = unsafe { getpid() };
    let mut v6 = true;
    // SAFETY: as above.
    if unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V6, &mut info) } != 0 {
        v6 = false;
        // SAFETY: as above.
        if unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V4, &mut info) } != 0 {
            return None;
        }
    }
    let c = &info.counters;
    let (numer, denom) = timebase();
    #[allow(clippy::cast_precision_loss)] // seconds and joules, shown to two figures
    let ticks = |n: u64| n as f64 * numer / denom / 1e9;
    #[allow(clippy::cast_precision_loss)]
    let energy = (v6 && c[ENERGY_NJ] > 0).then(|| c[ENERGY_NJ] as f64 / 1e9);
    Some(Usage {
        cpu_secs: ticks(c[USER_TIME]) + ticks(c[SYSTEM_TIME]),
        memory_bytes: c[PHYS_FOOTPRINT],
        energy_joules: energy,
    })
}

use crate::{Holding, Usage};

pub fn on_mains_power() -> Option<bool> {
    // SAFETY: the snapshot is a Core Foundation object this call owns ("Copy"), released below;
    // the type string is borrowed from it ("Get") and read before the release.
    unsafe {
        let snapshot = IOPSCopyPowerSourcesInfo();
        if snapshot.is_null() {
            return None;
        }
        let kind = IOPSGetProvidingPowerSourceType(snapshot);
        let answer = (!kind.is_null()).then(|| {
            // A CFString is an NSString (toll-free bridged).
            let s = &*kind.cast::<NSString>();
            s.to_string() == "AC Power"
        });
        CFRelease(snapshot);
        answer
    }
}

/// The Mac's hold: the activity, and the assertion while on mains power.
#[derive(Debug, Default)]
pub struct Hold {
    activity: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    assertion: Option<u32>,
}

impl Hold {
    pub fn hold(&mut self) {
        if self.activity.is_none() {
            let reason = NSString::from_str("Pyreal automation is running");
            self.activity = Some(
                // Latency critical: a background window's timers otherwise fire about 90 ms late,
                // halving a fight's ten ticks a second.
                NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                    NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                        | NSActivityOptions::LatencyCritical,
                    &reason,
                ),
            );
        }
        self.refresh();
    }

    pub fn refresh(&mut self) {
        if self.activity.is_none() {
            return;
        }
        let mains = on_mains_power().unwrap_or(true);
        match (mains, self.assertion) {
            (true, None) => {
                let kind = NSString::from_str("PreventUserIdleSystemSleep");
                let name = NSString::from_str("Pyreal automation is running");
                let mut id = 0u32;
                // SAFETY: both strings are live NSStrings (toll-free bridged CFStrings) for the
                // call, which copies what it keeps; `id` is written in place.
                let made = unsafe {
                    IOPMAssertionCreateWithName(
                        Retained::as_ptr(&kind).cast(),
                        IOPM_ASSERTION_LEVEL_ON,
                        Retained::as_ptr(&name).cast(),
                        &mut id,
                    )
                };
                if made == 0 {
                    self.assertion = Some(id);
                }
            }
            (false, Some(id)) => {
                // SAFETY: `id` is an assertion this hold made and has not released.
                unsafe { IOPMAssertionRelease(id) };
                self.assertion = None;
            }
            _ => {}
        }
    }

    pub fn release(&mut self) {
        if let Some(id) = self.assertion.take() {
            // SAFETY: `id` is an assertion this hold made and has not released.
            unsafe { IOPMAssertionRelease(id) };
        }
        if let Some(activity) = self.activity.take() {
            // SAFETY: `activity` is the object `beginActivityWithOptions:reason:` returned.
            unsafe { NSProcessInfo::processInfo().endActivity(&activity) };
        }
    }

    pub fn holding(&self) -> Holding {
        Holding {
            activity: self.activity.is_some(),
            idle_sleep_assertion: self.assertion.is_some(),
            execution_state: false,
        }
    }
}
