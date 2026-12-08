//! `--land-shade terrain|mesh`: the land's passability round the place, read off the original
//! land as the server judges it and coloured on the drawn ground as RynthSuite's Show Terrain
//! Passability (steep red, water blue) or Navmesh View (with the walkable ground green) colours
//! it in the client.

use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_engine::renderer::{land_cell, land_kind, LandShade, LAND_SIDE};
use pyreal_engine::world::{Area, Region};
use pyreal_navigation::passability::{land_passability, Footing};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
use pyreal_world_data::land_source::DatLandSource;

/// The client's colours (`horizon::land_view`), `0xAARRGGBB`, and its rim.
const STEEP: u32 = 0x30FF_2020;
const WATER: u32 = 0x3000_60FF;
const FLOOR: u32 = 0x1D30_E060;
const OUTLINE: f32 = 0.375;

/// `0xAARRGGBB` as the engine packs colours (`0xAABBGGRR`).
const fn packed(argb: u32) -> u32 {
    (argb & 0xFF00_FF00) | (argb >> 16 & 0xFF) | (argb & 0xFF) << 16
}

/// Colour the land within `radius` metres of block-local `at` in `block`, with the walkable
/// ground too when `floor`.
pub fn lay(
    shade: &mut LandShade,
    store: &Arc<RetailDatStore>,
    region: &Region,
    area: Area,
    (block, at): (u16, (f32, f32)),
    radius: f32,
    floor: bool,
) -> Result<usize, String> {
    let land = DatLandSource::new(Arc::clone(store), region).map_err(|e| e.to_string())?;
    let (cx, cy) = (
        pyreal_primitives::num::floor_to_i32(at.0 / 24.0).clamp(0, 7),
        pyreal_primitives::num::floor_to_i32(at.1 / 24.0).clamp(0, 7),
    );
    let index = u32::try_from(cx * 8 + cy + 1).map_err(|e| e.to_string())?;
    let here = Position::new(
        CellId(u32::from(block) << 16 | index),
        Frame::new(Vec3::new(at.0, at.1, 0.0), Quat::IDENTITY),
    );
    let (bx, by) = (i32::from(block >> 8), i32::from(block & 0xFF));
    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
    let behind = (LAND_SIDE / 2) as i32 - 1;
    let first = (bx * 8 + cx - behind, by * 8 + cy - behind);
    #[allow(clippy::cast_precision_loss)]
    let p = land_passability(&land, &here, radius.min(behind as f32 * 24.0), 7000);
    for c in &p.cells {
        let (Ok(ix), Ok(iy)) = (
            usize::try_from(c.gx - first.0),
            usize::try_from(c.gy - first.1),
        ) else {
            continue;
        };
        if ix < LAND_SIDE && iy < LAND_SIDE {
            let kinds = c.footing.map(|f| match f {
                None => land_kind::NONE,
                Some(Footing::Floor) => land_kind::FLOOR,
                Some(Footing::Wade) => land_kind::WADE,
                Some(Footing::Steep) => land_kind::STEEP,
                Some(Footing::Water) => land_kind::WATER,
            });
            shade.cells[ix * LAND_SIDE + iy] = land_cell(c.sw_to_ne, kinds, c.walls);
        }
    }
    let (fbx, fby) = (first.0.div_euclid(8), first.1.div_euclid(8));
    #[allow(clippy::cast_precision_loss)]
    let corner = area.block_origin(fbx, fby)
        + glam::Vec3::new(
            first.0.rem_euclid(8) as f32 * 24.0,
            first.1.rem_euclid(8) as f32 * 24.0,
            0.0,
        );
    shade.origin = corner.truncate();
    shade.colours = [if floor { FLOOR } else { 0 }, 0, STEEP, WATER].map(packed);
    shade.outline = OUTLINE;
    shade.on = true;
    Ok(p.triangles)
}
