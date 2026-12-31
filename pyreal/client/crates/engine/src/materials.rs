//! The bindless material table: one binding array holding every texture (partially bound, so the
//! table grows without filling every slot) and one storage buffer of material records. Beside
//! them, each picture's companions: the maps that go with a ground picture wherever a cell lays
//! it (an art pack's normal and surface, and the picture its steep slopes take), and where its
//! height is kept.
//!
//! A texture or material no longer drawn can be freed ([`MaterialTable::free_texture`],
//! [`MaterialTable::free_material`]); its slot is reused, a freed texture's slot sampling white
//! until then. Pinned ones (the sky's, the cover's) are never freed.

use std::num::NonZeroU32;

use crate::asset::material::{MaterialRecord, MATERIAL_RECORD_SIZE, NO_TEXTURE};
use crate::asset::texture::TexturePixels;
use crate::gpu::Gpu;
use crate::object_shaders::{needs, Effects};
use crate::EngineError;

/// Slots in the texture binding array.
pub const MAX_TEXTURES: u32 = 16_384;
/// Records the material buffer holds.
pub const MAX_MATERIALS: u32 = 65_536;
/// The texture every material without a base map samples: one white texel.
pub const WHITE: u32 = 0;

/// Where a ground picture's height is kept (its companions' fifth word); none of them: it has none
/// and blends as retail's.
pub mod height_in {
    /// In the picture's own alpha (an art pack's ground).
    pub const ALPHA: u32 = 1;
    /// In the blue of its surface companion (an art pack's material for a retail picture).
    pub const SURFACE: u32 = 2;
}

/// One mip level of a picture, as a copy takes it.
struct Level<'a> {
    mip: u32,
    bytes: &'a [u8],
    /// Bytes a row of texels (or blocks), and rows.
    row: u32,
    rows: u32,
    size: wgpu::Extent3d,
}

/// Mip level `mip` of `texture`, as a copy's target.
fn level_of(texture: &wgpu::Texture, mip: u32) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: mip,
        origin: wgpu::Origin3d::ZERO,
        aspect: wgpu::TextureAspect::All,
    }
}

fn levels(pixels: &TexturePixels) -> impl Iterator<Item = Level<'_>> {
    let block = if pixels.layout.is_block() { 4 } else { 1 };
    pixels.levels.iter().enumerate().map(move |(mip, bytes)| {
        let mip = u32::try_from(mip).unwrap_or(0);
        let across = (pixels.width >> mip).max(1).div_ceil(block);
        let rows = (pixels.height >> mip).max(1).div_ceil(block);
        Level {
            mip,
            bytes,
            row: across * pixels.layout.block_bytes(),
            rows,
            size: wgpu::Extent3d {
                width: across * block,
                height: rows * block,
                depth_or_array_layers: 1,
            },
        }
    })
}

fn empty_texture(device: &wgpu::Device, pixels: &TexturePixels) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: pixels.width,
            height: pixels.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: u32::try_from(pixels.levels.len()).unwrap_or(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: pixels.layout.wgpu_format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// A picture's texture made on a worker thread, and the texels to fill it with, for the frame's
/// thread to copy ([`MaterialTable::place_textures`]).
#[derive(Debug)]
pub struct MadeTexture {
    texture: wgpu::Texture,
    texels: wgpu::Buffer,
    copies: Vec<LevelCopy>,
    bytes: u64,
}

/// Where one mip level lies in [`MadeTexture::texels`].
#[derive(Debug)]
struct LevelCopy {
    mip: u32,
    layout: wgpu::TexelCopyBufferLayout,
    size: wgpu::Extent3d,
}

impl MadeTexture {
    /// `pixels` in a buffer of its own: the queue's own writes hold a lock the frame waits for.
    /// It records no commands: wgpu keeps every encoder it ever made, each with the memory of the
    /// most it recorded, so one a picture would never be given back. `None` on a device that is
    /// lost.
    #[must_use]
    pub fn new(device: &wgpu::Device, pixels: &TexturePixels) -> Option<Self> {
        let pad = |row: u32| u64::from(row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
        let texture = empty_texture(device, pixels);
        let size: u64 = levels(pixels).map(|l| pad(l.row) * u64::from(l.rows)).sum();
        let texels = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size,
            usage: wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        let mut copies = Vec::with_capacity(pixels.levels.len());
        {
            let mut to = texels.slice(..).get_mapped_range_mut().ok()?;
            let mut at = 0;
            for l in levels(pixels) {
                let step = pad(l.row);
                let mut row_at = at;
                for row in l.bytes.chunks_exact(l.row as usize) {
                    #[allow(clippy::cast_possible_truncation)]
                    let start = row_at as usize;
                    to.slice(start..start + row.len()).copy_from_slice(row);
                    row_at += step;
                }
                copies.push(LevelCopy {
                    mip: l.mip,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: at,
                        #[allow(clippy::cast_possible_truncation)]
                        bytes_per_row: Some(step as u32),
                        rows_per_image: Some(l.rows),
                    },
                    size: l.size,
                });
                at += step * u64::from(l.rows);
            }
        }
        texels.unmap();
        Some(Self {
            texture,
            texels,
            copies,
            bytes: pixels.byte_size() as u64,
        })
    }
}

/// Every texture the materials sample, and the records that point at them.
#[derive(Debug)]
pub struct MaterialTable {
    views: Vec<wgpu::TextureView>,
    textures: Vec<Option<wgpu::Texture>>,
    /// Each slot's bytes.
    sizes: Vec<u64>,
    texture_bytes: u64,
    free_textures: Vec<u32>,
    records: Vec<MaterialRecord>,
    /// What each record needs of the object shader.
    needs: Vec<Effects>,
    /// Whether each record is in use.
    live: Vec<bool>,
    free_records: Vec<u32>,
    /// Reused records to write again.
    rewritten: Vec<u32>,
    /// Records written since the last upload start here.
    uploaded: usize,
    /// Textures and materials never freed.
    pinned_textures: std::collections::BTreeSet<u32>,
    pinned_materials: std::collections::BTreeSet<u32>,
    pub buffer: wgpu::Buffer,
    /// Per texture slot: its normal, its surface, its steep slopes' picture, and that picture's
    /// metres a repeat ([`NO_TEXTURE`] where there is none); then where its height is kept
    /// ([`height_in`]), and its detail grain's slot, metres a repeat and strength (bits; no
    /// grain where the metres are nought).
    companions: Vec<[u32; 8]>,
    companions_dirty: bool,
    companion_buffer: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    group: Option<wgpu::BindGroup>,
    repeat: wgpu::Sampler,
    clamp: wgpu::Sampler,
    /// Held to the picture's edge across, repeated down; and the other way round.
    clamp_u: wgpu::Sampler,
    clamp_v: wgpu::Sampler,
    /// Android: the baked ground's slots, and a group like [`Self::group`] with
    /// those slots white, for the passes that draw into them ([`crate::ground_bake`]).
    #[cfg(target_os = "android")]
    bake_slots: Option<std::ops::Range<u32>>,
    #[cfg(target_os = "android")]
    bake_group: Option<wgpu::BindGroup>,
}

const REPEAT: wgpu::AddressMode = wgpu::AddressMode::Repeat;
const CLAMP: wgpu::AddressMode = wgpu::AddressMode::ClampToEdge;

impl MaterialTable {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material table"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // The vertex stage reads a face's height (crate::face_detail).
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: NonZeroU32::new(MAX_TEXTURES),
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let sampler = |label, u, v| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: u,
                address_mode_v: v,
                address_mode_w: v,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 8,
                ..Default::default()
            })
        };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("materials"),
            size: u64::from(MAX_MATERIALS) * MATERIAL_RECORD_SIZE,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let companion_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("texture companions"),
            size: u64::from(MAX_TEXTURES) * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut table = Self {
            views: Vec::new(),
            textures: Vec::new(),
            sizes: Vec::new(),
            texture_bytes: 0,
            free_textures: Vec::new(),
            records: Vec::new(),
            needs: Vec::new(),
            live: Vec::new(),
            free_records: Vec::new(),
            rewritten: Vec::new(),
            uploaded: 0,
            pinned_textures: std::collections::BTreeSet::new(),
            pinned_materials: std::collections::BTreeSet::new(),
            buffer,
            companions: Vec::new(),
            companions_dirty: true,
            companion_buffer,
            layout,
            #[cfg(target_os = "android")]
            bake_slots: None,
            #[cfg(target_os = "android")]
            bake_group: None,
            group: None,
            repeat: sampler("repeat", REPEAT, REPEAT),
            clamp: sampler("clamp", CLAMP, CLAMP),
            clamp_u: sampler("clamp across", CLAMP, REPEAT),
            clamp_v: sampler("clamp down", REPEAT, CLAMP),
        };
        // Slot 0 is white, so a lookup that finds nothing samples something harmless.
        let _ = table.add_texture(gpu, &TexturePixels::solid([255, 255, 255, 255]));
        table.pinned_textures.insert(WHITE);
        table
    }

    /// Frees texture `slot` (never white or a pinned one): its slot samples white until reused.
    pub fn free_texture(&mut self, slot: u32) {
        let i = slot as usize;
        if slot == WHITE
            || self.pinned_textures.contains(&slot)
            || self.textures.get(i).is_none_or(Option::is_none)
        {
            return;
        }
        self.textures[i] = None;
        self.views[i] = self.views[WHITE as usize].clone();
        self.texture_bytes -= self.sizes[i];
        self.sizes[i] = 0;
        self.companions[i] = [NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, 0, 0, 0, 0, 0];
        self.companions_dirty = true;
        self.free_textures.push(slot);
        self.group = None;
    }

    /// Frees material `index` (never a pinned one); its record is reused.
    pub fn free_material(&mut self, index: u32) {
        let i = index as usize;
        if self.pinned_materials.contains(&index) || !self.live.get(i).copied().unwrap_or(false) {
            return;
        }
        self.live[i] = false;
        self.free_records.push(index);
    }

    /// Keeps texture `slot` whatever draws it.
    pub fn pin_texture(&mut self, slot: u32) {
        self.pinned_textures.insert(slot);
    }

    /// Keeps material `index` whatever draws it.
    pub fn pin_material(&mut self, index: u32) {
        self.pinned_materials.insert(index);
    }

    /// The pinned textures and materials.
    #[must_use]
    pub fn pinned(&self) -> (Vec<u32>, Vec<u32>) {
        (
            self.pinned_textures.iter().copied().collect(),
            self.pinned_materials.iter().copied().collect(),
        )
    }

    /// Whether texture `slot` holds a picture.
    #[must_use]
    pub fn texture_live(&self, slot: u32) -> bool {
        self.textures
            .get(slot as usize)
            .is_some_and(Option::is_some)
    }

    /// Whether material `index` is in use.
    #[must_use]
    pub fn material_live(&self, index: u32) -> bool {
        self.live.get(index as usize).copied().unwrap_or(false)
    }

    /// Textures in use.
    #[must_use]
    pub fn live_textures(&self) -> usize {
        self.views.len() - self.free_textures.len()
    }

    /// Materials in use.
    #[must_use]
    pub fn live_materials(&self) -> usize {
        self.records.len() - self.free_records.len()
    }

    /// Uploads `pixels` to a new slot.
    ///
    /// # Errors
    /// The binding array is full.
    pub fn add_texture(&mut self, gpu: &Gpu, pixels: &TexturePixels) -> Result<u32, EngineError> {
        let slot = self.reserve_texture()?;
        self.fill_texture(gpu, slot, pixels);
        Ok(slot)
    }

    /// A slot for a picture still being made: it samples white until [`Self::fill_texture`], and
    /// nothing frees it meanwhile.
    ///
    /// # Errors
    /// The binding array is full.
    pub fn reserve_texture(&mut self) -> Result<u32, EngineError> {
        let reused = self.free_textures.pop();
        let slot = reused.unwrap_or_else(|| u32::try_from(self.views.len()).unwrap_or(u32::MAX));
        if slot >= MAX_TEXTURES {
            if let Some(s) = reused {
                self.free_textures.push(s);
            }
            return Err(EngineError::PoolFull("texture", 1));
        }
        // The first slot is white itself, filled at once.
        let Some(white) = self.views.first().cloned() else {
            return Ok(slot);
        };
        let none = [NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, 0, 0, 0, 0, 0];
        if reused.is_some() {
            let i = slot as usize;
            self.views[i] = white;
            self.textures[i] = None;
            self.sizes[i] = 0;
            self.companions[i] = none;
        } else {
            self.views.push(white);
            self.textures.push(None);
            self.sizes.push(0);
            self.companions.push(none);
        }
        self.companions_dirty = true;
        self.group = None;
        Ok(slot)
    }

    /// Uploads `pixels` into `slot`, reserved by [`Self::reserve_texture`].
    pub fn fill_texture(&mut self, gpu: &Gpu, slot: u32, pixels: &TexturePixels) {
        let texture = empty_texture(&gpu.device, pixels);
        for level in levels(pixels) {
            gpu.queue.write_texture(
                level_of(&texture, level.mip),
                level.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(level.row),
                    rows_per_image: Some(level.rows),
                },
                level.size,
            );
        }
        self.place_texture(slot, texture, pixels.byte_size() as u64);
    }

    /// Puts pictures made off the frame into their reserved slots, their copies recorded together.
    pub fn place_textures(&mut self, gpu: &Gpu, made: Vec<(u32, MadeTexture)>) {
        if made.is_empty() {
            return;
        }
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("pictures"),
            });
        for (slot, m) in made {
            for c in &m.copies {
                enc.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &m.texels,
                        layout: c.layout,
                    },
                    level_of(&m.texture, c.mip),
                    c.size,
                );
            }
            self.place_texture(slot, m.texture, m.bytes);
        }
        gpu.queue.submit([enc.finish()]);
    }

    /// Android: a picture made and drawn into elsewhere (the baked ground's), in
    /// `slot`, reserved by [`Self::reserve_texture`].
    #[cfg(target_os = "android")]
    pub fn place_own_texture(&mut self, slot: u32, texture: wgpu::Texture, bytes: u64) {
        self.place_texture(slot, texture, bytes);
    }

    /// Android: the baked ground's slots, left white in [`Self::bake_group`].
    #[cfg(target_os = "android")]
    pub fn set_bake_slots(&mut self, slots: std::ops::Range<u32>) {
        self.bake_slots = Some(slots);
        self.group = None;
    }

    /// Android: the bind group with the baked ground's slots white, once
    /// [`Self::upload`] has made it.
    #[cfg(target_os = "android")]
    #[must_use]
    pub fn bake_group(&self) -> Option<&wgpu::BindGroup> {
        self.bake_group.as_ref()
    }

    fn place_texture(&mut self, slot: u32, texture: wgpu::Texture, bytes: u64) {
        self.texture_bytes += bytes;
        crate::frame_work::note(|w| {
            w.textures += 1;
            w.texture_bytes += bytes;
        });
        let view = texture.create_view(&Default::default());
        let i = slot as usize;
        if i == self.views.len() {
            self.views.push(view);
            self.textures.push(Some(texture));
            self.sizes.push(bytes);
            self.companions
                .push([NO_TEXTURE, NO_TEXTURE, NO_TEXTURE, 0, 0, 0, 0, 0]);
            self.companions_dirty = true;
        } else if i < self.views.len() {
            self.views[i] = view;
            self.textures[i] = Some(texture);
            self.sizes[i] = bytes;
        }
        self.group = None;
    }

    /// The maps that go with picture `slot` wherever a cell lays it: `[normal, surface, steep
    /// picture, the steep picture's metres a repeat as bits]`.
    pub fn set_companions(&mut self, slot: u32, companions: [u32; 4]) {
        if let Some(c) = self.companions.get_mut(slot as usize) {
            c[..4].copy_from_slice(&companions);
            self.companions_dirty = true;
        }
    }

    /// Where ground picture `slot`'s height is kept, as [`height_in`]'s bits say.
    pub fn set_height_in(&mut self, slot: u32, bits: u32) {
        if let Some(c) = self.companions.get_mut(slot as usize) {
            c[4] = bits;
            self.companions_dirty = true;
        }
    }

    /// Ground picture `slot`'s detail grain: its picture, metres a repeat and strength.
    pub fn set_detail(&mut self, slot: u32, detail: u32, size: f32, strength: f32) {
        if let Some(c) = self.companions.get_mut(slot as usize) {
            c[5] = detail;
            c[6] = size.to_bits();
            c[7] = strength.to_bits();
            self.companions_dirty = true;
        }
    }

    /// Picture `slot`'s companions.
    #[must_use]
    pub fn companions(&self, slot: u32) -> Option<[u32; 8]> {
        self.companions.get(slot as usize).copied()
    }

    /// Adds a record; its index is what draws name.
    ///
    /// # Errors
    /// The material buffer is full.
    pub fn add_material(&mut self, record: MaterialRecord) -> Result<u32, EngineError> {
        if let Some(index) = self.free_records.pop() {
            self.records[index as usize] = record;
            self.needs[index as usize] = needs(&record);
            self.live[index as usize] = true;
            if (index as usize) < self.uploaded {
                self.rewritten.push(index);
            }
            return Ok(index);
        }
        let index = u32::try_from(self.records.len()).unwrap_or(u32::MAX);
        if index >= MAX_MATERIALS {
            return Err(EngineError::PoolFull("material", 1));
        }
        self.records.push(record);
        self.needs.push(needs(&record));
        self.live.push(true);
        Ok(index)
    }

    /// Adds `rows` one after another, kept for good; the first one's index.
    ///
    /// # Errors
    /// The material buffer is full.
    pub fn add_rows(&mut self, rows: &[MaterialRecord]) -> Result<u32, EngineError> {
        let full = || EngineError::PoolFull("material", 1);
        let first = u32::try_from(self.records.len()).map_err(|_| full())?;
        let end = u32::try_from(self.records.len() + rows.len()).map_err(|_| full())?;
        if end > MAX_MATERIALS {
            return Err(full());
        }
        self.records.extend_from_slice(rows);
        self.needs.extend(rows.iter().map(needs));
        self.live.resize(self.records.len(), true);
        self.pinned_materials.extend(first..end);
        Ok(first)
    }

    /// Writes `record` over live material `index` (a face given its detail, or losing it): every
    /// draw naming it draws the new record from the next upload.
    pub fn set_material(&mut self, index: u32, record: MaterialRecord) {
        if !self.live.get(index as usize).copied().unwrap_or(false) {
            return;
        }
        self.records[index as usize] = record;
        self.needs[index as usize] = needs(&record);
        if (index as usize) < self.uploaded {
            self.rewritten.push(index);
        }
    }

    #[must_use]
    pub fn material(&self, index: u32) -> Option<&MaterialRecord> {
        self.records.get(index as usize)
    }

    /// What material `index` needs of the object shader; everything when there is none.
    #[must_use]
    pub fn needs(&self, index: u32) -> Effects {
        self.needs
            .get(index as usize)
            .copied()
            .unwrap_or(Effects::ALL)
    }

    /// Writes the records added since the last call, and rebuilds the bind group when a texture
    /// was added.
    pub fn upload(&mut self, gpu: &Gpu) {
        for index in std::mem::take(&mut self.rewritten) {
            let mut bytes = Vec::new();
            self.records[index as usize].write(&mut bytes);
            gpu.queue.write_buffer(
                &self.buffer,
                u64::from(index) * MATERIAL_RECORD_SIZE,
                &bytes,
            );
        }
        if self.uploaded < self.records.len() {
            let mut bytes = Vec::new();
            for r in &self.records[self.uploaded..] {
                r.write(&mut bytes);
            }
            gpu.queue.write_buffer(
                &self.buffer,
                self.uploaded as u64 * MATERIAL_RECORD_SIZE,
                &bytes,
            );
            self.uploaded = self.records.len();
        }
        if self.companions_dirty {
            let bytes: Vec<u8> = self
                .companions
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            gpu.queue.write_buffer(&self.companion_buffer, 0, &bytes);
            self.companions_dirty = false;
        }
        if self.group.is_none() {
            crate::frame_work::note(|w| w.bind_groups += 1);
            #[cfg(target_os = "android")]
            {
                self.bake_group = self.bake_slots.clone().map(|slots| {
                    let white = &self.views[0];
                    let views: Vec<&wgpu::TextureView> = self
                        .views
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            if slots.contains(&(i as u32)) {
                                white
                            } else {
                                v
                            }
                        })
                        .collect();
                    self.make_group(gpu, &views)
                });
            }
            let views: Vec<&wgpu::TextureView> = self.views.iter().collect();
            self.group = Some(self.make_group(gpu, &views));
        }
    }

    /// The table's bind group over `views`.
    fn make_group(&self, gpu: &Gpu, views: &[&wgpu::TextureView]) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material table"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureViewArray(views),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.companion_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_u),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_v),
                },
            ],
        })
    }

    /// The bind group, once [`Self::upload`] has made it.
    #[must_use]
    pub fn group(&self) -> Option<&wgpu::BindGroup> {
        self.group.as_ref()
    }

    #[must_use]
    pub fn texture_count(&self) -> usize {
        self.views.len()
    }

    #[must_use]
    pub fn texture_bytes(&self) -> u64 {
        self.texture_bytes
    }

    /// The bytes of the texture in `slot`; nought for a free or unknown one.
    #[must_use]
    pub fn slot_bytes(&self, slot: u32) -> u64 {
        let i = slot as usize;
        if self.textures.get(i).is_some_and(Option::is_some) {
            self.sizes[i]
        } else {
            0
        }
    }

    #[must_use]
    pub fn material_count(&self) -> usize {
        self.records.len()
    }
}
