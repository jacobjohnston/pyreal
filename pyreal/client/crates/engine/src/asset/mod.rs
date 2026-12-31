//! Dat records converted into what the GPU pools hold, on the CPU and with no device: meshes,
//! decoded pictures, material descriptions and the parts an object draws.

#[cfg(feature = "natural-edges")]
pub mod corners;
pub mod material;
pub mod mesh;
pub mod object;
pub mod texture;
