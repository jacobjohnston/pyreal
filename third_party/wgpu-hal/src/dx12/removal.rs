//! Pyreal's patch (`PYREAL.md`): why Direct3D 12 removed a device, and where its work stopped.
//!
//! [`set_enabled`] before the instance is made turns on Direct3D's own record of a removal
//! (DRED): the operations each command list got through, the pass markers among them, and the
//! resources at a page fault's address. [`super::Device::removal_report`] reads it back, with the
//! removal's reason, which every device gives whether or not the record was on.

use alloc::{format, string::String, vec::Vec};
use core::fmt::Write as _;
use core::sync::atomic::{AtomicBool, Ordering};

use windows::core::Interface as _;
use windows::Win32::Foundation;
use windows::Win32::Graphics::{Direct3D12, Dxgi};

/// Whether devices made from now keep the record.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Operations shown before the first one a list didn't finish.
const BEFORE: u32 = 4;
/// The most command lists and resources a report names.
const MOST_LISTS: usize = 6;
const MOST_ALLOCATIONS: usize = 12;

/// Keeps the record for devices made after this (it costs a little each command).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether [`set_enabled`] asked for the record.
#[must_use]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turns the record on for the process, before a device is made, when [`set_enabled`] asked.
pub(super) fn configure(lib: &super::D3D12Lib, factory: &super::device_creation::DeviceFactory) {
    if !enabled() {
        return;
    }
    let settings: Option<Direct3D12::ID3D12DeviceRemovedExtendedDataSettings> = match factory {
        super::device_creation::DeviceFactory::Independent(f) => unsafe {
            f.GetConfigurationInterface(&Direct3D12::CLSID_D3D12DeviceRemovedExtendedData)
        }
        .ok(),
        super::device_creation::DeviceFactory::Legacy => lib.debug_interface_of(),
    };
    let Some(settings) = settings else {
        log::warn!("Direct3D's removal record is not available");
        return;
    };
    unsafe {
        settings.SetAutoBreadcrumbsEnablement(Direct3D12::D3D12_DRED_ENABLEMENT_FORCED_ON);
        settings.SetPageFaultEnablement(Direct3D12::D3D12_DRED_ENABLEMENT_FORCED_ON);
    }
    if let Ok(s1) = settings.cast::<Direct3D12::ID3D12DeviceRemovedExtendedDataSettings1>() {
        unsafe { s1.SetBreadcrumbContextEnablement(Direct3D12::D3D12_DRED_ENABLEMENT_FORCED_ON) };
    }
    log::info!("Direct3D's removal record is on");
}

/// The name of a removal reason.
fn reason_name(hr: windows::core::HRESULT) -> &'static str {
    match hr {
        Dxgi::DXGI_ERROR_DEVICE_HUNG => "hung (a command ran too long or the GPU faulted)",
        Dxgi::DXGI_ERROR_DEVICE_REMOVED => "removed",
        Dxgi::DXGI_ERROR_DEVICE_RESET => "reset (a badly formed command)",
        Dxgi::DXGI_ERROR_DRIVER_INTERNAL_ERROR => "driver internal error",
        Dxgi::DXGI_ERROR_INVALID_CALL => "invalid call",
        Foundation::E_OUTOFMEMORY => "out of memory",
        _ => "other",
    }
}

/// The name of a breadcrumb operation.
fn op_name(op: Direct3D12::D3D12_AUTO_BREADCRUMB_OP) -> String {
    use Direct3D12 as d;
    let name = match op {
        d::D3D12_AUTO_BREADCRUMB_OP_SETMARKER => "marker",
        d::D3D12_AUTO_BREADCRUMB_OP_BEGINEVENT => "begin pass",
        d::D3D12_AUTO_BREADCRUMB_OP_ENDEVENT => "end pass",
        d::D3D12_AUTO_BREADCRUMB_OP_DRAWINSTANCED => "draw",
        d::D3D12_AUTO_BREADCRUMB_OP_DRAWINDEXEDINSTANCED => "draw indexed",
        d::D3D12_AUTO_BREADCRUMB_OP_EXECUTEINDIRECT => "execute indirect",
        d::D3D12_AUTO_BREADCRUMB_OP_DISPATCH => "dispatch",
        d::D3D12_AUTO_BREADCRUMB_OP_COPYBUFFERREGION => "copy buffer",
        d::D3D12_AUTO_BREADCRUMB_OP_COPYTEXTUREREGION => "copy texture",
        d::D3D12_AUTO_BREADCRUMB_OP_COPYRESOURCE => "copy resource",
        d::D3D12_AUTO_BREADCRUMB_OP_RESOLVESUBRESOURCE => "resolve",
        d::D3D12_AUTO_BREADCRUMB_OP_CLEARRENDERTARGETVIEW => "clear target",
        d::D3D12_AUTO_BREADCRUMB_OP_CLEARUNORDEREDACCESSVIEW => "clear storage",
        d::D3D12_AUTO_BREADCRUMB_OP_CLEARDEPTHSTENCILVIEW => "clear depth",
        d::D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER => "barrier",
        d::D3D12_AUTO_BREADCRUMB_OP_PRESENT => "present",
        d::D3D12_AUTO_BREADCRUMB_OP_RESOLVEQUERYDATA => "resolve queries",
        d::D3D12_AUTO_BREADCRUMB_OP_BUILDRAYTRACINGACCELERATIONSTRUCTURE => {
            "build acceleration structure"
        }
        d::D3D12_AUTO_BREADCRUMB_OP_COPYRAYTRACINGACCELERATIONSTRUCTURE => {
            "copy acceleration structure"
        }
        d::D3D12_AUTO_BREADCRUMB_OP_EMITRAYTRACINGACCELERATIONSTRUCTUREPOSTBUILDINFO => {
            "acceleration structure sizes"
        }
        d::D3D12_AUTO_BREADCRUMB_OP_DISPATCHRAYS => "dispatch rays",
        d::D3D12_AUTO_BREADCRUMB_OP_DISPATCHMESH => "dispatch mesh",
        d::D3D12_AUTO_BREADCRUMB_OP_BARRIER => "barrier",
        d::D3D12_AUTO_BREADCRUMB_OP_BEGIN_COMMAND_LIST => "begin list",
        _ => return format!("op {}", op.0),
    };
    String::from(name)
}

/// A wide string from the record, or `None` for a null one.
///
/// # Safety
/// `s` is null or a NUL-terminated wide string the record holds.
unsafe fn wide(s: windows::core::PCWSTR) -> Option<String> {
    if s.is_null() {
        return None;
    }
    unsafe { s.to_string() }.ok()
}

/// The lists in `out` that didn't finish, each with its last operations and the pass markers
/// up to where it stopped.
///
/// # Safety
/// `out` came from `GetAutoBreadcrumbsOutput1` on a device that is still alive.
unsafe fn breadcrumbs(out: &Direct3D12::D3D12_DRED_AUTO_BREADCRUMBS_OUTPUT1, report: &mut String) {
    let mut node = out.pHeadAutoBreadcrumbNode;
    let mut shown = 0usize;
    let mut finished = 0usize;
    while let Some(n) = unsafe { node.as_ref() } {
        node = n.pNext;
        let count = n.BreadcrumbCount;
        let last = unsafe { n.pLastBreadcrumbValue.as_ref() }
            .copied()
            .unwrap_or(0);
        if last >= count || n.pCommandHistory.is_null() {
            finished += 1;
            continue;
        }
        if shown == MOST_LISTS {
            let _ = write!(report, "\n  (more lists)");
            break;
        }
        shown += 1;
        let list = unsafe { wide(n.pCommandListDebugNameW) }.unwrap_or_else(|| "unnamed".into());
        let queue = unsafe { wide(n.pCommandQueueDebugNameW) }.unwrap_or_else(|| "unnamed".into());
        let _ = write!(
            report,
            "\n  list \"{list}\" on queue \"{queue}\": {last} of {count} operations finished"
        );
        let history = unsafe { core::slice::from_raw_parts(n.pCommandHistory, count as usize) };
        for i in last.saturating_sub(BEFORE)..(last + 1).min(count) {
            let mark = if i == last { "  <- not finished" } else { "" };
            let _ = write!(report, "\n    {i}: {}{mark}", op_name(history[i as usize]));
        }
        // The pass markers at or before the stop, the last few.
        if !n.pBreadcrumbContexts.is_null() && n.BreadcrumbContextsCount > 0 {
            let contexts = unsafe {
                core::slice::from_raw_parts(
                    n.pBreadcrumbContexts,
                    n.BreadcrumbContextsCount as usize,
                )
            };
            let before: Vec<String> = contexts
                .iter()
                .filter(|c| c.BreadcrumbIndex <= last)
                .filter_map(|c| {
                    unsafe { wide(c.pContextString) }.map(|s| format!("{}: {s}", c.BreadcrumbIndex))
                })
                .collect();
            let from = before.len().saturating_sub(3);
            for c in &before[from..] {
                let _ = write!(report, "\n    marker {c}");
            }
        }
    }
    if shown == 0 {
        let _ = write!(report, "\n  every recorded list finished ({finished})");
    }
}

/// The resources at and lately freed from a page fault's address.
///
/// # Safety
/// `out` came from `GetPageFaultAllocationOutput` on a device that is still alive.
unsafe fn page_fault(out: &Direct3D12::D3D12_DRED_PAGE_FAULT_OUTPUT, report: &mut String) {
    if out.PageFaultVA == 0 {
        let _ = write!(report, "\n  no page fault");
        return;
    }
    let _ = write!(report, "\n  page fault at 0x{:x}", out.PageFaultVA);
    for (what, head) in [
        ("there", out.pHeadExistingAllocationNode),
        ("freed lately", out.pHeadRecentFreedAllocationNode),
    ] {
        let mut node = head;
        let mut names = Vec::new();
        while let Some(n) = unsafe { node.as_ref() } {
            node = n.pNext;
            if names.len() == MOST_ALLOCATIONS {
                names.push(String::from("..."));
                break;
            }
            let name = unsafe { wide(n.ObjectNameW) }.unwrap_or_else(|| "unnamed".into());
            names.push(format!("{name} (type {})", n.AllocationType.0));
        }
        if !names.is_empty() {
            let _ = write!(report, "\n  {what}: {}", names.join(", "));
        }
    }
}

impl super::Device {
    /// Why Direct3D removed this device and, when [`set_enabled`] was on before it was made,
    /// where its work stopped. `None` while the device is fine.
    pub fn removal_report(&self) -> Option<String> {
        let hr = match unsafe { self.raw.GetDeviceRemovedReason() } {
            Ok(()) => return None,
            Err(e) => e.code(),
        };
        let mut report = format!(
            "Direct3D removed the device: {} (0x{:08x})",
            reason_name(hr),
            hr.0
        );
        if !enabled() {
            let _ = write!(report, "\n  the removal record was off for this run");
            return Some(report);
        }
        let Ok(dred) = self
            .raw
            .cast::<Direct3D12::ID3D12DeviceRemovedExtendedData1>()
        else {
            let _ = write!(
                report,
                "\n  the removal record can't be read on this system"
            );
            return Some(report);
        };
        match unsafe { dred.GetAutoBreadcrumbsOutput1() } {
            Ok(out) => unsafe { breadcrumbs(&out, &mut report) },
            Err(e) => {
                let _ = write!(report, "\n  no operations recorded ({e})");
            }
        }
        match unsafe { dred.GetPageFaultAllocationOutput() } {
            Ok(out) => unsafe { page_fault(&out, &mut report) },
            Err(e) => {
                let _ = write!(report, "\n  no page fault record ({e})");
            }
        }
        Some(report)
    }
}
