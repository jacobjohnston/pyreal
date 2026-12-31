//! Where a fellowship's leader is, in words, from the landblock the server's list gives. The
//! places are those Pyreal carries for February 2005, which this server's world began as.

use std::sync::LazyLock;

use crate::pieces::Pieces;
use crate::ui::panels::admin::near_town;
use crate::ui::panels::map::{
    coords_text_f64, dungeon_name, places_file, read_places, Place, PlaceKind,
};

/// How near a known place stands to a landblock that is on the land, in the game's coordinates.
const NEAR: f64 = 4.0;

static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
    let file = places_file(pyreal_primitives::EraId::Infiltration);
    Pieces::built_in()
        .get(file)
        .map(read_places)
        .unwrap_or_default()
});

/// The dungeons whose portals lead into `landblock`, by name.
fn dungeons(landblock: u16) -> Vec<&'static str> {
    let mut names: Vec<&str> = Vec::new();
    for p in PLACES.iter().filter(|p| p.kind == PlaceKind::Dungeon) {
        let into = p.to.map(|to| to.cell.0);
        let inside = into.is_some_and(|c| c >> 16 == u32::from(landblock) && c & 0xFFFF >= 0x100);
        let name = dungeon_name(&p.name);
        if inside && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The place of `landblock`, whose middle is at `middle` on the map: a dungeon's name, or its
/// coordinates and the town it is by. Empty where no known place is near: a dungeon Pyreal does
/// not know has a landblock too, and its coordinates would mislead.
pub(super) fn place(landblock: u16, middle: (f64, f64)) -> String {
    let names = dungeons(landblock);
    if !names.is_empty() {
        return names.join(" or ");
    }
    let (ns, ew) = middle;
    let near = |p: &Place| (p.ns - ns).abs() < NEAR && (p.ew - ew).abs() < NEAR;
    if !PLACES.iter().any(near) {
        return String::new();
    }
    let at = coords_text_f64(middle);
    match near_town(&PLACES, ns, ew) {
        Some(town) => format!("{at}, {}{}", town[..1].to_lowercase(), &town[1..]),
        None => at,
    }
}
