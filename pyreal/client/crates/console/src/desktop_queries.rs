//! Read-only desktop queries. Native pointers never escape these calls.

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[link(name = "user32")]
extern "system" {
    fn GetCaretBlinkTime() -> u32;
    fn GetMonitorInfoW(monitor: *mut core::ffi::c_void, info: *mut MonitorInfo) -> i32;
}

pub fn caret_blink_millis() -> u32 {
    // SAFETY: this read-only query takes no pointers and retains no resources.
    unsafe { GetCaretBlinkTime() }
}

pub fn monitor_work_area(handle: isize) -> Option<(i32, i32, i32, i32)> {
    Some(edges(&monitor_info(handle)?.work))
}

pub fn monitor_area(handle: isize) -> Option<(i32, i32, i32, i32)> {
    Some(edges(&monitor_info(handle)?.monitor))
}

fn edges(r: &Rect) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.right, r.bottom)
}

fn monitor_info(handle: isize) -> Option<MonitorInfo> {
    if handle == 0 || handle == -1 {
        return None;
    }
    let mut info = MonitorInfo {
        size: u32::try_from(std::mem::size_of::<MonitorInfo>()).ok()?,
        ..MonitorInfo::default()
    };
    // SAFETY: the system validates the opaque monitor handle. `info` is a complete initialized
    // writable structure whose size matches the native layout; neither pointer is retained.
    if unsafe { GetMonitorInfoW(handle as *mut core::ffi::c_void, &mut info) } == 0 {
        return None;
    }
    Some(info)
}

/// `MEMORY_BASIC_INFORMATION`, its native layout: the system fills every field.
#[repr(C)]
#[allow(dead_code)]
struct MemoryBasicInformation {
    base: *mut core::ffi::c_void,
    allocation_base: *mut core::ffi::c_void,
    allocation_protect: u32,
    #[cfg(target_pointer_width = "64")]
    partition_id: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

const MEM_COMMIT: u32 = 0x1000;

#[link(name = "kernel32")]
extern "system" {
    fn VirtualQuery(
        address: *const core::ffi::c_void,
        info: *mut MemoryBasicInformation,
        length: usize,
    ) -> usize;
}

/// The pages from `at` up that share its state, as `(first, end, allocation base, state)`.
fn region(at: usize) -> Option<(usize, usize, usize, u32)> {
    let mut info = MemoryBasicInformation {
        base: core::ptr::null_mut(),
        allocation_base: core::ptr::null_mut(),
        allocation_protect: 0,
        #[cfg(target_pointer_width = "64")]
        partition_id: 0,
        size: 0,
        state: 0,
        protect: 0,
        kind: 0,
    };
    let length = std::mem::size_of::<MemoryBasicInformation>();
    // SAFETY: a read-only query of this process's address space; `info` is a complete writable
    // structure of `length` bytes and is not retained.
    if unsafe { VirtualQuery(at as *const core::ffi::c_void, &mut info, length) } != length {
        return None;
    }
    let first = info.base as usize;
    Some((
        first,
        first + info.size,
        info.allocation_base as usize,
        info.state,
    ))
}

/// The calling thread's stack: its committed pages (the most it has used, guard page included)
/// and its whole reservation, bytes.
pub fn stack_use() -> Option<(usize, usize)> {
    let here = 0u8;
    let at = std::hint::black_box(&here) as *const u8 as usize;
    let (_, top, bottom, _) = region(at)?;
    // Up from the reservation's foot, past the pages never committed, to the first one in use.
    let mut lowest = bottom;
    while lowest < top {
        let (_, end, _, state) = region(lowest)?;
        if state == MEM_COMMIT {
            break;
        }
        lowest = end;
    }
    Some((top - lowest, top - bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_that_is_gone_has_no_area() {
        for gone in [0, -1, 0x7fff_fff1] {
            assert_eq!(monitor_area(gone), None);
            assert_eq!(monitor_work_area(gone), None);
        }
    }
}
