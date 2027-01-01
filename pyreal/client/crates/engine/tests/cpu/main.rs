//! The engine's CPU half, with no device and no dats: mesh conversion, the material fallbacks,
//! the pools' allocator, the frame graph's checks, the record layouts, the land field, the
//! frame's jitter, upscaler and dynamic resolution, and every shader.

mod adapter;
mod ambience;
mod backends;
mod bolts_alone;
mod bulk;
mod cells;
mod clusters;
mod conversion;
#[cfg(feature = "natural-edges")]
mod corners;
mod cover;
mod crowded;
mod far;
mod fire_cards;
mod fogs;
mod gpu_reset;
mod graph;
mod halos;
mod heavens;
mod ice_within;
mod inside;
mod lamp_copies;
mod land;
mod layout;
mod leaf_cards;
mod light_vapour;
mod lobes;
mod materials;
mod object_shaders;
mod outdoor_light;
mod puff_runs;
mod shaders;
mod shadows;
mod shore;
mod skin;
mod sky_line;
mod smoke_cards;
mod temporal;
mod vapour;
mod vapour_half;
mod vendor_scale;
mod water;
mod water_heights;
mod water_patches;
mod wet;
