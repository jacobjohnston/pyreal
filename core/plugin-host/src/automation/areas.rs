//! What the game's data says of a landblock for Hunting a route's area check: whether it is a
//! dungeon's and where its interior cells stand, read as RynthAi's recovery planner reads them
//! (`NavRecoveryPlanner.IsDungeonLandblock` and the cells `NearAnyCell` looks at).

use pyreal_assets::world::{CellLandblock, EnvCell, LandblockInfo};
use pyreal_assets::Decode;
use pyreal_automation::hunt::Landblock;
use pyreal_automation::Place;
use pyreal_primitives::DataId;

use crate::gamedata::PluginGameData;

/// Landblock `block` as the area check needs it; `None` when the data can't be read. A dungeon's
/// has no land of its own: every height 0, at least one interior cell and no building, the same
/// test ACE uses. The far north-west corner is left out, as some real land there is flat at
/// height 0 (`ComputeIsDungeon`).
#[must_use]
pub fn landblock(data: &dyn PluginGameData, block: u16) -> Option<Landblock> {
    let base = u32::from(block) << 16;
    let id = base | 0xFFFF;
    let land = CellLandblock::decode_payload(DataId(id), &data.read_cell(id)?).ok()?;
    let info = (land.lbi_exists != 0)
        .then(|| data.read_cell(base | 0xFFFE))
        .flatten()
        .and_then(|b| LandblockInfo::decode_payload(DataId(base | 0xFFFE), &b).ok());
    let cells: Vec<Place> = info.as_ref().map_or_else(Vec::new, |i| {
        (0..i.num_cells)
            .filter_map(|n| {
                let cell = base | (0x0100 + n);
                let c = EnvCell::decode_payload(DataId(cell), &data.read_cell(cell)?).ok()?;
                let o = c.frame.origin;
                Some(Place {
                    cell,
                    x: o.x,
                    y: o.y,
                    z: o.z,
                })
            })
            .collect()
    });
    let (x, y) = (block >> 8, block & 0xFF);
    let corner = x < 0x08 && y > 0xF8;
    let flat = land.height.iter().all(|&h| h == 0);
    let dungeon = !corner
        && info
            .as_ref()
            .is_some_and(|i| i.num_cells > 0 && i.buildings.is_empty())
        && flat;
    Some(Landblock {
        dungeon,
        flat,
        cells,
    })
}
