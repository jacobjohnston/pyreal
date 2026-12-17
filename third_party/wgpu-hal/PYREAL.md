# wgpu-hal 31.0.1, patched for Pyreal

This is wgpu-hal 31.0.1 from crates.io (MIT or Apache-2.0, `LICENSE.MIT` and `LICENSE.APACHE`),
patched in through `[patch.crates-io]` in the workspace's `Cargo.toml`. The first commit that
added it holds the crate as published. The changes since are Pyreal's.

## The change

On Direct3D 12, wgpu-hal writes each shader as HLSL and compiles it to DXIL with DXC every time
a pipeline is made. It keeps the result only in memory for that run, and wgpu has no pipeline
cache for Direct3D 12. On the Surface (Intel Arc 140V) that made a warm start spend 17 s making
pipelines, against 6 s on Vulkan with its pipeline cache.

The patch keeps the DXIL in files:

- `src/dx12/disk_cache.rs` (new): one file per compiled shader in the folder `set_dir` names,
  under a subfolder for this crate's version. Each file is named by a 128-bit hash of what the
  compile reads: this crate's version, the compiler, the HLSL, its entry point, the target and the
  flags. A mark, the key, the length and a checksum wrap the bytes. A file that doesn't match is
  compiled again, and nothing here can fail a pipeline.
- `src/dx12/device.rs`, in `load_shader`: before DXC runs, the file for the key is read and its
  DXIL used. After DXC runs, its output is written. FXC's output is never kept.
- `src/dx12/mod.rs`: `pub mod disk_cache`.

Pyreal sets the folder to `Cache\dxil` in its settings folder (`pyreal-engine`'s
`pipeline_cache::set_dir`) and logs how many shaders were read and how many compiled.

## The removal record

When the driver resets the GPU (a Windows TDR), wgpu only says the device was lost. A second
change reads Direct3D 12's own record of the removal (DRED):

- `src/dx12/removal.rs` (new): `set_enabled` turns on the auto-breadcrumbs, the pass markers
  among them and the page-fault record, for devices made after it. `Device::removal_report`
  gives the removal reason (`GetDeviceRemovedReason`, always) and, with the record on, the
  operations each unfinished command list got through and the resources at a page fault.
- `src/dx12/instance.rs`: `removal::configure` runs after the debug layer is set up, before any
  device is made.
- `src/dx12/mod.rs`: `pub mod removal`.
- `src/auxil/dxgi/d3d12_lib.rs`: `D3D12Lib::debug_interface_of` for the settings interface.

Pyreal turns the record on for a week after a device loss (`pyreal-engine`'s `gpu_reset`) or
with `PYREAL_DX12_REMOVAL_RECORD=1`, and logs the report when a device is lost.

## The command list

DLSS and FSR record their work into a Direct3D 12 command list, and wgpu-hal keeps its list
private. A third change hands it out:

- `src/dx12/mod.rs`: `CommandEncoder::raw_list`, the open list of an encoder Pyreal reaches
  through `wgpu::CommandEncoder::as_hal_mut` (`pyreal-engine`'s `vendor_scale`).

## The static DXC

wgpu-hal 31 caps `mach-dxcompiler-rs` at 0.1.4 because 0.1.5 needs a newer MSVC toolset than
Visual Studio 2022's. Pyreal's Windows builds already link 0.1.7, so a fourth change lifts the cap:

- `Cargo.toml`: `mach-dxcompiler-rs` is `0.1.4` (0.1.4 or any later 0.1).

The first frame on macOS, a change carried on 30.0.1, is upstream's own since 31
(gfx-rs/wgpu#10302).

## The window back in front on macOS

Once a window has been visible, `acquire_texture` skips `nextDrawable` whenever the window's
`occlusionState` lacks the Visible bit (the workaround for gfx-rs/wgpu#8309). On an M2 on Sequoia
that bit stayed unset for 8.7 minutes after the player clicked the window back to the front, so
nothing was presented and the old picture stayed while the game played on (a player's report). A
fifth change tries the key window anyway:

- `src/metal/hidden_tries.rs` (new): `HiddenTries`, when a window AppKit calls hidden is tried.
  Only the key window is, on the main thread. A try that finds no drawable or waits longer than
  250 ms means the window really is hidden (the display asleep, the screen locked), and the
  window is skipped for 1 s, then 2 s, up to 64 s. Becoming key again, or the Visible bit, starts
  afresh. Its tests are plain `std`: `rustc --edition 2021 --test src/metal/hidden_tries.rs`.
- `src/metal/surface.rs`: `acquire_texture` asks `HiddenTries` before reporting occlusion, and
  tells it how the try went.
- `src/metal/mod.rs`: `Surface::hidden_tries`.

Keep this change until upstream stops trusting `occlusionState` alone.

## Updating wgpu

When wgpu moves to a new wgpu-hal, copy the new version from crates.io over this folder in a
commit of its own. Apply the changes above again, then update this file and the version
in the workspace's `[patch.crates-io]` comment. If upstream wgpu-hal gains a Direct3D 12 shader
or pipeline cache of its own, remove the patch and this folder.
