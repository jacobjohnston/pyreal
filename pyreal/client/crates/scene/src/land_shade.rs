//! The land's passability laid on the drawn ground round the character
//! ([`pyreal_client_contract::overlay::LandShade`]): worked out from the original land when the
//! character steps into another land cell or the ask changes, and placed in render space each
//! frame, so it stays on the ground as the world recentres. The trap zones are placed each frame,
//! indoors too.

use std::time::{Duration, Instant};

use pyreal_client_contract::overlay::{LandShade, LAND_FLOORS, LAND_TRAPS};
use pyreal_client_runtime::character::Character;
use pyreal_engine::renderer::{land_cell, land_kind, LAND_SIDE};
use pyreal_navigation::passability::{land_passability, Footing, CELL};
use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

/// How often the passability is worked out again while the character stays in one cell: landblocks
/// arriving late are coloured soon after.
const AGAIN: Duration = Duration::from_secs(2);

const _: () = assert!(LAND_TRAPS == pyreal_engine::renderer::LAND_TRAPS);
const _: () = assert!(LAND_FLOORS == pyreal_engine::renderer::LAND_FLOORS);

/// The cells of the grid west and south of the character's own.
#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
const BEHIND: i32 = (LAND_SIDE / 2) as i32 - 1;

/// The ask and the grid last worked out for it.
#[derive(Debug, Default)]
pub struct LandShadeState {
    ask: Option<LandShade>,
    /// The character's cell and the ask the grid was worked out for, and when.
    made: Option<((i32, i32), LandShade, Instant)>,
    cells: Vec<u32>,
    /// The grid's south-west corner.
    corner: Option<Position>,
}

/// A footing as the engine names its kind.
const fn kind(f: Footing) -> u32 {
    match f {
        Footing::Floor => land_kind::FLOOR,
        Footing::Wade => land_kind::WADE,
        Footing::Steep => land_kind::STEEP,
        Footing::Water => land_kind::WATER,
    }
}

/// The land cell (east, north, across the world) at world metres `(x, y)`.
fn cell_at(x: f32, y: f32) -> (i32, i32) {
    (
        pyreal_primitives::num::floor_to_i32(x / CELL),
        pyreal_primitives::num::floor_to_i32(y / CELL),
    )
}

/// The south-west corner of world cell `(gx, gy)` as a position; `None` off the world.
fn corner_of(gx: i32, gy: i32) -> Option<Position> {
    let (bx, by) = (
        u32::try_from(gx.div_euclid(8)).ok()?,
        u32::try_from(gy.div_euclid(8)).ok()?,
    );
    if bx > 0xFF || by > 0xFF {
        return None;
    }
    let (cx, cy) = (gx.rem_euclid(8), gy.rem_euclid(8));
    let index = u32::try_from(cx * 8 + cy + 1).ok()?;
    #[allow(clippy::cast_precision_loss)]
    let origin = Vec3::new(cx as f32 * CELL, cy as f32 * CELL, 0.0);
    Some(Position::new(
        CellId(bx << 24 | by << 16 | index),
        Frame::new(origin, Quat::IDENTITY),
    ))
}

impl LandShadeState {
    /// Colour the land as `ask` says from the next frame; `None` stops.
    pub fn set(&mut self, ask: Option<LandShade>) {
        self.ask = ask;
    }

    /// The engine's colouring for this frame round `character`, `offset` added to its render
    /// space; off with no ask or no character, and only the trap zones indoors.
    pub fn frame(
        &mut self,
        character: Option<&Character>,
        offset: glam::Vec3,
    ) -> pyreal_engine::renderer::LandShade {
        let mut out = pyreal_engine::renderer::LandShade::default();
        let (Some(ask), Some(c)) = (self.ask, character) else {
            self.made = None;
            return out;
        };
        out.outline = ask.outline;
        out.dots = ask.dots;
        if ask.trap >> 24 != 0 {
            out.trap = crate::gpu::packed_rgba(ask.trap);
            for (slot, t) in out.traps.iter_mut().zip(ask.traps.iter().flatten()) {
                let at = crate::bridge::frame_point(&c.render_frame_of(t.at)) + offset;
                *slot = at.extend(t.radius);
                out.trap_count += 1;
            }
            for (slot, f) in out.floors.iter_mut().zip(ask.floors.iter().flatten()) {
                let place = |p| crate::bridge::frame_point(&c.render_frame_of(p)) + offset;
                *slot = (place(f.from), place(f.to));
                out.floor_count += 1;
            }
        }
        let here = c.position();
        if !here.cell.is_outdoor() {
            return out;
        }
        // The grid's own ask: the trap zones change as the character walks without changing it.
        let ask = LandShade {
            trap: 0,
            traps: [None; LAND_TRAPS],
            floors: [None; LAND_FLOORS],
            ..ask
        };
        let (x, y) = pyreal_navigation::passability::world_xy(&here);
        let cell = cell_at(x, y);
        let stale = self
            .made
            .is_none_or(|(at, was, when)| at != cell || was != ask || when.elapsed() > AGAIN);
        if stale {
            self.work_out(c, &here, cell, ask);
        }
        let Some(corner) = self.corner else {
            return out;
        };
        let at = crate::bridge::frame_point(&c.render_frame_of(corner)) + offset;
        out.origin = at.truncate();
        out.cells.copy_from_slice(&self.cells);
        out.colours = [ask.floor, ask.wade, ask.steep, ask.water].map(crate::gpu::packed_rgba);
        out.on = true;
        out
    }

    /// The grid round the character standing at `here`, in world cell `cell`.
    fn work_out(&mut self, c: &Character, here: &Position, cell: (i32, i32), ask: LandShade) {
        let side = LAND_SIDE;
        let first = (cell.0 - BEHIND, cell.1 - BEHIND);
        self.cells.clear();
        self.cells.resize(side * side, 0);
        // The grid reaches this far from anywhere in the character's cell.
        #[allow(clippy::cast_precision_loss)]
        let reach = BEHIND as f32 * CELL;
        let land = c.land();
        let p = land_passability(&**land, here, ask.radius.min(reach), ask.most);
        for l in &p.cells {
            let (Ok(ix), Ok(iy)) = (
                usize::try_from(l.gx - first.0),
                usize::try_from(l.gy - first.1),
            ) else {
                continue;
            };
            if ix >= side || iy >= side {
                continue;
            }
            let kinds = l.footing.map(|f| f.map_or(land_kind::NONE, kind));
            self.cells[ix * side + iy] = land_cell(l.sw_to_ne, kinds, l.walls);
        }
        self.corner = corner_of(first.0, first.1);
        self.made = Some((cell, ask, Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cells_corner_is_its_blocks_cell() {
        let p = corner_of(0xA9 * 8 + 3, 0xB4 * 8 + 7).expect("in the world");
        assert_eq!(p.cell, CellId(0xA9B4_0000 | (3 * 8 + 7 + 1)));
        assert_eq!(p.frame.origin, Vec3::new(72.0, 168.0, 0.0));
        assert!(corner_of(-1, 4).is_none());
        assert!(corner_of(256 * 8, 4).is_none());
    }

    #[test]
    fn the_grid_reaches_the_longest_radius_from_anywhere_in_its_cell() {
        // From the character's cell's west or south edge to the grid's, RynthNav's widest radius.
        #[allow(clippy::cast_precision_loss)]
        let room = BEHIND as f32 * CELL;
        assert!(room >= 150.0, "{room}");
        assert!(BEHIND >= 0 && usize::try_from(BEHIND * 2 + 2).expect("small") <= LAND_SIDE);
    }
}
