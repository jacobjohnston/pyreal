//! `--land-shade terrain|subtle|mesh`: the land's passability round the place, read off the
//! original land as the server judges it and coloured on the drawn ground as RynthSuite's Show
//! Terrain Passability (steep red, water blue; Visible or Subtle) or Navmesh View (with the
//! walkable ground green) colours it in the client, with the End of Retail's trap zones and lava
//! and acid floors in the place's landblock in purple.

use std::sync::Arc;

use pyreal_dat::RetailDatStore;
use pyreal_engine::renderer::{
    land_cell, land_kind, LandShade, LAND_FLOORS, LAND_SIDE, LAND_TRAPS,
};
use pyreal_engine::world::{Area, Region};
use pyreal_navigation::passability::{land_passability, Footing};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};
use pyreal_world_data::land_source::DatLandSource;

/// The client's colours (`horizon::land_view`), `0xAARRGGBB`, and its rim.
const STEEP: u32 = 0x30FF_2020;
const WATER: u32 = 0x3000_60FF;
const TRAP: u32 = 0x30B0_40FF;
const FLOOR: u32 = 0x1D30_E060;
const OUTLINE: f32 = 0.375;
/// Show Terrain Passability's Subtle (`horizon::land_view::SUBTLE`, `SUBTLE_OUTLINE`,
/// `SUBTLE_DOTS`): its fill's share of Visible, its rim's opacity and the metres between its dots.
const SUBTLE: f32 = 0.2;
const SUBTLE_OUTLINE: f32 = OUTLINE * 0.7;
const SUBTLE_DOTS: f32 = 0.8;

/// `argb` with its alpha scaled by `strength`, as the client fades it.
fn faded(argb: u32, strength: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let a = (f32::from((argb >> 24) as u8) * strength.clamp(0.0, 1.0)).round() as u32;
    (a << 24) | (argb & 0x00FF_FFFF)
}

/// `0xAARRGGBB` as the engine packs colours (`0xAABBGGRR`).
const fn packed(argb: u32) -> u32 {
    (argb & 0xFF00_FF00) | (argb >> 16 & 0xFF) | (argb & 0xFF) << 16
}

/// Colour the land within `radius` metres of block-local `at` in `block`, with the walkable
/// ground too when `floor`, the steep ground and water as Subtle draws them when `subtle`.
pub fn lay(
    shade: &mut LandShade,
    store: &Arc<RetailDatStore>,
    region: &Region,
    area: Area,
    (block, at): (u16, (f32, f32)),
    radius: f32,
    (floor, subtle): (bool, bool),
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
    let strength = if subtle { SUBTLE } else { 1.0 };
    shade.colours = [
        if floor { FLOOR } else { 0 },
        0,
        faded(STEEP, strength),
        faded(WATER, strength),
    ]
    .map(packed);
    // The trap zones nearest the place, each as far round as the body's middle sets it off.
    let mut spots = pyreal_navigation::dungeon::known_hazards::spots(
        pyreal_navigation::dungeon::known_hazards::HazardWorld::Eor,
        &[],
        block,
    );
    let far = |s: &pyreal_navigation::dungeon::portals::PatrolPortal| {
        (s.x - f64::from(at.0)).powi(2) + (s.y - f64::from(at.1)).powi(2)
    };
    spots.sort_by(|a, b| far(a).total_cmp(&far(b)));
    shade.trap = packed(faded(TRAP, strength));
    shade.trap_count = 0;
    for (slot, s) in shade.traps.iter_mut().zip(spots.iter().take(LAND_TRAPS)) {
        #[allow(clippy::cast_possible_truncation)]
        let (local, radius) = (
            glam::Vec3::new(s.x as f32, s.y as f32, s.z as f32),
            s.radius as f32,
        );
        *slot = (area.block_origin(bx, by) + local).extend(radius);
        shade.trap_count += 1;
    }
    // The cells the list covers whole, as boxes round their floors, the nearest first.
    land.load_block_cells(pyreal_primitives::LandblockId(block));
    let cells = pyreal_navigation::LandNavSource::new(&land, |_| None);
    let mut boxes = pyreal_navigation::dungeon::known_hazards::floor_boxes(
        pyreal_navigation::dungeon::known_hazards::HazardWorld::Eor,
        &[],
        block,
        |c| pyreal_navigation::NavSource::env_cell(&cells, c),
    )
    .unwrap_or_default();
    let far = |b: &pyreal_navigation::dungeon::known_hazards::FloorBox| {
        (0.5 * (b.low.x + b.high.x) - at.0).powi(2) + (0.5 * (b.low.y + b.high.y) - at.1).powi(2)
    };
    boxes.sort_by(|a, b| far(a).total_cmp(&far(b)));
    shade.floor_count = 0;
    for (slot, b) in shade.floors.iter_mut().zip(boxes.iter().take(LAND_FLOORS)) {
        let place =
            |v: pyreal_primitives::Vec3| area.block_origin(bx, by) + glam::Vec3::new(v.x, v.y, v.z);
        *slot = (place(b.low), place(b.high));
        shade.floor_count += 1;
    }
    (shade.outline, shade.dots) = if subtle {
        (SUBTLE_OUTLINE, SUBTLE_DOTS)
    } else {
        (OUTLINE, 0.0)
    };
    shade.on = true;
    Ok(p.triangles)
}
