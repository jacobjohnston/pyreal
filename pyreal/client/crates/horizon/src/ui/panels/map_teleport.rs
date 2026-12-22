//! An administrator's Teleport Here on the maps' right-click menus: the server's `@teleloc` for
//! the spot clicked, outdoors on the ground there and in a dungeon on the floor of its room, a
//! little over either so the character doesn't land inside it.

use pyreal_primitives::Position;

use crate::art::{AcArt as _, Art};
use crate::ui::dungeon_view::{self as dv, Scene};

/// The menu row.
pub const TELEPORT_HERE: &str = "Teleport Here";
/// How far over the ground or floor the character is put, in metres.
pub const LIFT: f32 = 0.5;
/// Why the row is greyed or left out.
pub const OFF_THE_MAP: &str = "This location is outside the map.";
pub const OPEN_SEA: &str = "This location is in open water.";
pub const NO_GROUND: &str = "Terrain elevation is unknown at this location.";
pub const NO_FLOOR: &str = "No floor was found at this location.";

/// The `@teleloc` line for `cell` at `(x, y, z)`, in the order `@loc` gives them.
#[must_use]
pub fn teleloc_line(cell: u32, (x, y, z): (f32, f32, f32)) -> String {
    format!("@teleloc 0x{cell:08X} [{x:.3} {y:.3} {z:.3}]")
}

/// The `@teleloc` line for `at`, its rotation (`w x y z`) after the spot when it is turned.
#[must_use]
pub fn teleloc_at(at: &Position) -> String {
    let o = at.frame.origin;
    let line = teleloc_line(at.cell.0, (o.x, o.y, o.z));
    let q = at.frame.rotation;
    if q == pyreal_primitives::Quat::IDENTITY {
        line
    } else {
        format!("{line} {:.6} {:.6} {:.6} {:.6}", q.w, q.x, q.y, q.z)
    }
}

/// The line for map coordinates `(ns, ew)`, on the ground of the data `art` holds, or why there
/// is none.
///
/// # Errors
/// The spot is off the map or open sea, or the data has no ground there.
pub fn outdoor_line(art: &Art, (ns, ew): (f64, f64)) -> Result<String, &'static str> {
    let at = super::map::position_at(ns, ew).ok_or(OFF_THE_MAP)?;
    let store = art.ac_data().ok_or(NO_GROUND)?;
    let region = pyreal_world_data::landblock::load_region(&store).map_err(|_| NO_GROUND)?;
    let land = pyreal_world_data::land_source::DatLandSource::new(store, &region)
        .map_err(|_| NO_GROUND)?;
    let block =
        pyreal_primitives::LandblockId(u16::try_from(at.cell.0 >> 16).map_err(|_| NO_GROUND)?);
    if land.all_water(block) == Some(true) {
        return Err(OPEN_SEA);
    }
    let (x, y) = (at.frame.origin.x, at.frame.origin.y);
    let z = land.ground_height(block, x, y).ok_or(NO_GROUND)?;
    Ok(teleloc_line(at.cell.0, (x, y, z + LIFT)))
}

/// The line for `spot` (landblock metres) on the dungeon map `scene`, on the floor the map picks
/// there, or why there is none.
///
/// # Errors
/// No floor of the levels shown lies under `spot`.
pub fn dungeon_line(scene: &Scene<'_>, spot: (f32, f32)) -> Result<String, &'static str> {
    let (room, z) = dv::floor_cell_under(scene, spot).ok_or(NO_FLOOR)?;
    let cell = u32::from(scene.floors.block) << 16 | u32::from(room);
    Ok(teleloc_line(cell, (spot.0, spot.1, z + LIFT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_cell_in_hex_and_the_spot_as_loc_does() {
        assert_eq!(
            teleloc_line(0xA9B4_0019, (84.0, 7.1, 94.5)),
            "@teleloc 0xA9B40019 [84.000 7.100 94.500]"
        );
        assert_eq!(
            teleloc_line(0x01F6_0100, (50.25, -100.0, -11.5)),
            "@teleloc 0x01F60100 [50.250 -100.000 -11.500]"
        );
    }

    #[test]
    fn a_spot_off_the_map_or_without_data_has_no_line() {
        let art = Art::empty();
        assert_eq!(outdoor_line(&art, (120.0, 0.0)), Err(OFF_THE_MAP));
        assert_eq!(outdoor_line(&art, (42.0, 33.5)), Err(NO_GROUND));
    }
}
