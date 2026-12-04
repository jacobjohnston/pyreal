# wgpu-hal 30.0.1, patched for Pyreal

This is wgpu-hal 30.0.1 from crates.io (MIT or Apache-2.0, `LICENSE.MIT` and `LICENSE.APACHE`),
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
- `src/dx12/mod.rs`: `pub mod removal`, and `D3D12Lib::debug_interface_of` for the settings
  interface.

Pyreal turns the record on for a week after a device loss (`pyreal-engine`'s `gpu_reset`) or
with `PYREAL_DX12_REMOVAL_RECORD=1`, and logs the report when a device is lost.

## The command list

DLSS and FSR record their work into a Direct3D 12 command list, and wgpu-hal keeps its list
private. A third change hands it out:

- `src/dx12/mod.rs`: `CommandEncoder::raw_list`, the open list of an encoder Pyreal reaches
  through `wgpu::CommandEncoder::as_hal_mut` (`pyreal-engine`'s `vendor_scale`).

## The first frame on macOS

wgpu-hal 30.0.1 skips `nextDrawable` and reports the surface occluded whenever the window's
`occlusionState` lacks the Visible bit (the workaround for gfx-rs/wgpu#8309). A window just put on
the screen can lack that bit until AppKit updates it, and on some Macs (an M2 on Sequoia was
reported) it stayed that way for seconds or minutes, with nothing presented and the window grey.
A fourth change is upstream's fix for it, gfx-rs/wgpu#10302 (merged for wgpu 31, not in 30.0.2):

- `src/metal/mod.rs`: `Surface::has_been_visible`.
- `src/metal/surface.rs`: `acquire_texture` reports occlusion only once the window has been
  visible; until then it acquires a drawable, which returns at once.

Remove this change when wgpu moves to a release that includes #10302.

## Updating wgpu

When wgpu moves to a new wgpu-hal, copy the new version from crates.io over this folder in a
commit of its own. Apply the changes above again, then update this file and the version
in the workspace's `[patch.crates-io]` comment. If upstream wgpu-hal gains a Direct3D 12 shader
or pipeline cache of its own, remove the patch and this folder.
