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
Visual Studio 2022's. Pyreal's Windows builds link 0.1.9, so a fourth change lifts the cap:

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

## Direct3D 12's debug messages

wgpu-hal read the debug layer's messages from the exception record itself, which holds only a
length and an address, so none ever reached the log. A sixth change reads the text at that address:

- `src/auxil/dxgi/exception.rs`: `output_debug_string_handler`.

## The buffers of a ray tracing build

The debug layer then showed that the vertices, indices and instances an acceleration structure is
built from were left in the common state (`RESOURCE_BARRIER_BEFORE_AFTER_MISMATCH`), so the barrier
after a build named the wrong state. A seventh change gives them the state Direct3D 12 asks for:

- `src/dx12/conv.rs`: `map_buffer_usage_to_state` maps both build inputs to
  `NON_PIXEL_SHADER_RESOURCE`.

## The textures picked pixel by pixel on Vulkan

naga marks a texture picked by a varying index `NonUniform`, but not the pair it makes of it and
its sampler, which is where Vulkan reads the mark (VUID-RuntimeSpirv-NonUniform-06274). A driver may
then give a pixel its neighbour's texture. An eighth change marks the pair:

- `src/vulkan/non_uniform.rs` (new): `mark_sampled_images`, over the SPIR-V naga wrote.
- `src/vulkan/device.rs`: both places that call `naga::back::spv::write_vec` run it after.

## Discarded pixels on Vulkan

naga writes `discard` as `OpKill`, which stops the pixel, where WGSL, Direct3D and Metal keep it
running for the derivatives of the pixels beside it. On an Intel Arc 140V a tree fading between two
levels then had broken normals and filled-in gaps, hundreds of pixels a frame. A ninth change
writes `OpDemoteToHelperInvocation` instead, where the device has it (all of Vulkan 1.3):

- `src/vulkan/demote.rs` (new): `demote_kills`, over the SPIR-V naga wrote.
- `src/vulkan/device.rs`: run beside `mark_sampled_images`.
- `src/vulkan/adapter.rs`, `src/vulkan/mod.rs`: `demote_to_helper`, the device's feature.

## Records read from buffers on Qualcomm

`let lamp = lamps[i];` is one `OpLoad` of a whole structure. Passed on to a function, Qualcomm's own
Vulkan driver reads some of its members from the wrong place: what follows a `vec3` four bytes too
far on. On an Adreno 750 (Android 17) the light clusters missed most of the lamps that touched them
and listed others that did not. The same members loaded one by one are right. A tenth change loads
them so, only under that driver and only on the GPUs seen to misread them:

| Adreno | Seen by |
|---|---|
| 650, X1-85 | [gfx-rs/wgpu#10621](https://github.com/gfx-rs/wgpu/issues/10621), with a standalone test |
| 750 | [Pyreal's pull request 28](https://github.com/jacobjohnston/pyreal/pull/28) |
| 830 | [google/dawn#114](https://github.com/google/dawn/pull/114), which loads them the same way |

The 740 was tried in the first and reads them right. The standalone test there tells whether another
GPU belongs in the list, or whether a newer driver no longer needs it.

- `src/vulkan/records.rs` (new): `split_record_loads`, over the SPIR-V naga wrote, and
  `misread`, the GPUs.
- `src/vulkan/device.rs`: run after `mark_sampled_images`.
- `src/vulkan/adapter.rs`, `src/vulkan/mod.rs`: `split_records`, on for those GPUs.
  `PYREAL_SPLIT_RECORDS` (0 or 1) sets it either way.

`pyreal-engine`'s `backends::` tests run all three over the shaders and say when naga needs none.

## A large texture array on Metal

Metal must be told which textures a pass may read through an argument buffer, and wgpu-hal calls
`useResource` for each texture of a bind group in every pass that sets it. Pyreal's material table
holds thousands of textures and about 20 passes set it. At 4,477 textures on an M5 Pro the GPU then
took 38 ms a frame where 1,477 took 16, most of it in gaps between the passes. An eleventh change
gives the group one residency set instead, and the number of textures no longer changes the frame:

- `src/metal/table_set.rs` (new): `TableSet`, the textures of a group's sampled arrays of 64 or
  more, and `LastWrite`, when a texture was last written. Metal doesn't hold a pass back for a
  texture that is only in a residency set, so one written in the last 2 s keeps its `useResource`.
- `src/metal/device.rs`: `create_bind_group` fills the set.
- `src/metal/command.rs`: `set_bind_group` hands it to the command buffer once, and
  `transition_textures` notes the writes.
- `src/metal/mod.rs`, `src/metal/surface.rs`: the fields.

It needs macOS 15 or iOS 18; older systems keep the calls. `PYREAL_TABLE_SET=0` turns it off.

## Updating wgpu

When wgpu moves to a new wgpu-hal, copy the new version from crates.io over this folder in a
commit of its own. Apply the changes above again, then update this file and the version
in the workspace's `[patch.crates-io]` comment. If upstream wgpu-hal gains a Direct3D 12 shader
or pipeline cache of its own, remove the patch and this folder.
