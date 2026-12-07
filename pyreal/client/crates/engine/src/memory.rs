//! What the engine holds in video memory, for the performance panel: its own count of the big
//! owners ([`MemoryUse`]), and the device's figure where the platform reports one
//! ([`device_memory`]). Both are cheap enough to ask for once a second.

use crate::gpu::Gpu;
use crate::world::AssetLoader;
use crate::Engine;

/// The bytes a texture of `format`, `size`, `mips` levels and `samples` takes, every level and
/// layer counted; what the driver pads or aligns is not.
#[must_use]
pub fn picture_bytes(
    format: wgpu::TextureFormat,
    size: wgpu::Extent3d,
    dimension: wgpu::TextureDimension,
    mips: u32,
    samples: u32,
) -> u64 {
    let (bw, bh) = format.block_dimensions();
    let block = u64::from(
        format
            .block_copy_size(None)
            .or_else(|| {
                let depth = format.block_copy_size(Some(wgpu::TextureAspect::DepthOnly));
                let stencil = format.block_copy_size(Some(wgpu::TextureAspect::StencilOnly));
                depth.map(|d| d + stencil.unwrap_or(0))
            })
            // Depth24Plus and its kin copy no bytes; drivers keep them in four.
            .unwrap_or(4),
    );
    let mut bytes = 0;
    for level in 0..mips.max(1) {
        let w = (size.width >> level).max(1);
        let h = (size.height >> level).max(1);
        let d = if dimension == wgpu::TextureDimension::D3 {
            (size.depth_or_array_layers >> level).max(1)
        } else {
            size.depth_or_array_layers.max(1)
        };
        bytes += u64::from(w.div_ceil(bw)) * u64::from(h.div_ceil(bh)) * u64::from(d) * block;
    }
    bytes * u64::from(samples.max(1))
}

/// The bytes `texture` takes ([`picture_bytes`]).
#[must_use]
pub fn texture_bytes(texture: &wgpu::Texture) -> u64 {
    picture_bytes(
        texture.format(),
        texture.size(),
        texture.dimension(),
        texture.mip_level_count(),
        texture.sample_count(),
    )
}

/// The engine's count of its big owners of video memory, bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryUse {
    /// The pictures each frame is drawn through: the size-dependent targets, the upscaler's
    /// history, the shadow atlas and the land's maps.
    pub frame_pictures: u64,
    /// The big vapour bodies' half-size picture.
    pub vapour: u64,
    /// The material table's pictures from the dats, and its records.
    pub textures: u64,
    /// The material table's pictures from the art pack.
    pub pack_textures: u64,
    /// The vertex, index and instance pools and the tables the cull pass reads.
    pub geometry: u64,
    /// The particles' buffer.
    pub particles: u64,
}

impl MemoryUse {
    /// Every part together.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.frame_pictures
            + self.vapour
            + self.textures
            + self.pack_textures
            + self.geometry
            + self.particles
    }

    /// Each part with its name, in the panel's order.
    #[must_use]
    pub fn parts(&self) -> [(&'static str, u64); 6] {
        [
            ("FRAME PICTURES", self.frame_pictures),
            ("VAPOUR", self.vapour),
            ("GAME TEXTURES", self.textures),
            ("PACK TEXTURES", self.pack_textures),
            ("GEOMETRY", self.geometry),
            ("PARTICLES", self.particles),
        ]
    }
}

impl Engine {
    /// What the engine holds now, with `loader` telling the pack's pictures from the dats'.
    #[must_use]
    pub fn memory_use(&self, loader: &AssetLoader) -> MemoryUse {
        let (frame_pictures, vapour) = self.renderer.picture_bytes();
        let pack_textures = loader.pack_texture_bytes(&self.materials);
        MemoryUse {
            frame_pictures,
            vapour,
            textures: (self.materials.texture_bytes() + self.materials.buffer.size())
                .saturating_sub(pack_textures),
            pack_textures,
            geometry: self.scene.buffer_bytes(),
            particles: self.renderer.particle_bytes(),
        }
    }
}

/// What the device itself reports the game holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceMemory {
    /// The graphics API that said so.
    pub api: &'static str,
    /// Bytes in use.
    pub used: u64,
    /// Bytes the device suggests staying under, where it says.
    pub budget: Option<u64>,
}

/// The device's own figure, on Metal (its allocated size and recommended working set), Direct3D
/// 12 (the adapter's local budget and use) and Vulkan with `VK_EXT_memory_budget` (its device-local
/// heaps'); `None` elsewhere.
#[must_use]
pub fn device_memory(gpu: &Gpu) -> Option<DeviceMemory> {
    #[cfg(target_os = "macos")]
    if let Some(m) = metal(gpu) {
        return Some(m);
    }
    #[cfg(windows)]
    if let Some(m) = dx12(gpu) {
        return Some(m);
    }
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(m) = vulkan(gpu) {
        return Some(m);
    }
    let _ = gpu;
    None
}

#[cfg(target_os = "macos")]
fn metal(gpu: &Gpu) -> Option<DeviceMemory> {
    use objc2_metal::MTLDevice;
    // SAFETY: the device is only read, and outlives the call.
    #[allow(unsafe_code)]
    let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Metal>() }?;
    let raw = hal.raw_device();
    Some(DeviceMemory {
        api: "METAL",
        used: raw.currentAllocatedSize() as u64,
        budget: Some(raw.recommendedMaxWorkingSetSize()),
    })
}

#[cfg(windows)]
fn dx12(gpu: &Gpu) -> Option<DeviceMemory> {
    use windows::Win32::Graphics::Dxgi::{
        DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
    };
    // SAFETY: the adapter is only read, and outlives the call.
    #[allow(unsafe_code)]
    let hal = unsafe { gpu.adapter.as_hal::<wgpu::hal::api::Dx12>() }?;
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: `info` is a valid place for the answer, and node 0 is the adapter's only node.
    #[allow(unsafe_code)]
    unsafe {
        hal.raw_adapter()
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
    }
    .ok()?;
    Some(DeviceMemory {
        api: "DIRECT3D",
        used: info.CurrentUsage,
        budget: Some(info.Budget),
    })
}

#[cfg(any(windows, target_os = "linux"))]
fn vulkan(gpu: &Gpu) -> Option<DeviceMemory> {
    use ash::vk;
    // SAFETY: the device is only read, and outlives the call.
    #[allow(unsafe_code)]
    let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Vulkan>() }?;
    if !hal
        .enabled_device_extensions()
        .contains(&ash::ext::memory_budget::NAME)
    {
        return None;
    }
    let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
    let mut props = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
    // SAFETY: the physical device is the instance's, and the budget extension is enabled on it.
    #[allow(unsafe_code)]
    unsafe {
        hal.shared_instance()
            .raw_instance()
            .get_physical_device_memory_properties2(hal.raw_physical_device(), &mut props);
    }
    let heaps = props.memory_properties.memory_heaps_as_slice();
    let local = |i: &usize| heaps[*i].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL);
    let (mut used, mut most) = (0, 0);
    for i in (0..heaps.len()).filter(local) {
        used += budget.heap_usage[i];
        most += budget.heap_budget[i];
    }
    Some(DeviceMemory {
        api: "VULKAN",
        used,
        budget: Some(most),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(width: u32, height: u32, layers: u32) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        }
    }

    #[test]
    fn a_picture_counts_its_levels_blocks_and_samples() {
        use wgpu::{TextureDimension::*, TextureFormat as F};
        // The 4K vapour picture: half of 3840 by 2160 in half floats.
        assert_eq!(
            picture_bytes(F::Rgba16Float, extent(1920, 1080, 1), D2, 1, 1),
            1920 * 1080 * 8
        );
        // A full chain: 4x4, 2x2, 1x1 of four bytes.
        assert_eq!(
            picture_bytes(F::Rgba8Unorm, extent(4, 4, 1), D2, 3, 1),
            (16 + 4 + 1) * 4
        );
        // Compressed blocks round up: a 6x6 BC1 is four 8-byte blocks, its 3x3 level one.
        assert_eq!(
            picture_bytes(F::Bc1RgbaUnorm, extent(6, 6, 1), D2, 2, 1),
            4 * 8 + 8
        );
        // Layers stay through the levels of an array; a volume's halve.
        assert_eq!(
            picture_bytes(F::R8Unorm, extent(2, 2, 4), D2, 2, 1),
            4 * 4 + 4
        );
        assert_eq!(picture_bytes(F::R8Unorm, extent(2, 2, 4), D3, 2, 1), 16 + 2);
        // Depth formats with no copy size count four bytes; samples multiply.
        assert_eq!(
            picture_bytes(F::Depth24Plus, extent(8, 8, 1), D2, 1, 4),
            8 * 8 * 4 * 4
        );
        assert_eq!(
            picture_bytes(F::Depth32FloatStencil8, extent(2, 2, 1), D2, 1, 1),
            4 * 5
        );
    }

    #[test]
    fn the_total_is_every_part() {
        let m = MemoryUse {
            frame_pictures: 400 << 20,
            vapour: 132 << 20,
            textures: 300 << 20,
            pack_textures: 180 << 20,
            geometry: 520 << 20,
            particles: 8 << 20,
        };
        assert_eq!(m.total(), (400 + 132 + 300 + 180 + 520 + 8) << 20);
        assert_eq!(m.parts().iter().map(|(_, b)| b).sum::<u64>(), m.total());
    }
}
