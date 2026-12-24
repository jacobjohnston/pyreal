//! Where the character's recall and summoning spells lead and what its tie spells are tied to, as
//! the line each spell's tooltip and details show. A spell whose place is not known has no line.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyreal_client_runtime::travel::{SpellPlace, SpellPlaces};
use pyreal_primitives::num::math::hypot;
use pyreal_primitives::Position;

use super::panels::map::{cell_underground, coords_text_f64, spot, Place, PlaceKind};

/// How near a town or landmark a landing is, in map units, to be there, and to be near it.
const THERE: f64 = 1.0;
const NEAR: f64 = 3.0;

/// The lines by spell, kept until what they were made of changes.
#[derive(Debug, Default)]
pub struct SpellLines {
    from: Option<(Arc<SpellPlaces>, Arc<Vec<Place>>, bool)>,
    lines: BTreeMap<u32, String>,
}

impl SpellLines {
    /// Take up what is known of the spells' places, to be named by the world's `marks`.
    pub fn follow(
        &mut self,
        known: &Arc<SpellPlaces>,
        marks: &Arc<Vec<Place>>,
        store: Option<&pyreal_dat::RetailDatStore>,
    ) {
        if self.from.as_ref().is_some_and(|(k, m, data)| {
            Arc::ptr_eq(k, known) && Arc::ptr_eq(m, marks) && *data == store.is_some()
        }) {
            return;
        }
        let below = |cell: u32| store.and_then(|s| cell_underground(s, cell));
        self.lines = known
            .iter()
            .filter_map(|(id, at)| Some((*id, line(at, marks, &below)?)))
            .collect();
        self.from = Some((Arc::clone(known), Arc::clone(marks), store.is_some()));
    }

    /// What spell `id`'s tooltip says of its place, when known.
    #[must_use]
    pub fn line(&self, id: u32) -> Option<&str> {
        self.lines.get(&id).map(String::as_str)
    }
}

/// The line for one spell: `Destination: Arwic (33.6N 56.8E)`, or `Tied to: ` and the place for a
/// tie spell. A tie to a portal the character has not been through names the portal. `below` says
/// whether a cell is in a dungeon, when the game's data tells.
#[must_use]
pub fn line(
    at: &SpellPlace,
    marks: &[Place],
    below: &dyn Fn(u32) -> Option<bool>,
) -> Option<String> {
    let known = &at.place;
    let Some(to) = &known.to else {
        return known.portal.as_ref().map(|p| format!("Tied to: {p}"));
    };
    let place = place_text(to, known.name.as_deref(), marks, below);
    let label = if at.ties { "Tied to" } else { "Destination" };
    Some(format!("{label}: {place}"))
}

/// The place at `to`, which the world's portals call `name`: a dungeon by its name alone; a place
/// on the land by the town or landmark it is at, `name`, or the town or landmark it is near, with
/// its coordinates.
fn place_text(
    to: &Position,
    name: Option<&str>,
    marks: &[Place],
    below: &dyn Fn(u32) -> Option<bool>,
) -> String {
    if to.cell.0 & 0xFFFF >= 0x100 && below(to.cell.0) != Some(false) {
        return name.unwrap_or("An unnamed dungeon").to_owned();
    }
    let (ns, ew) = spot(to);
    let nearest = marks
        .iter()
        .filter(|m| matches!(m.kind, PlaceKind::Town | PlaceKind::Landmark))
        .map(|m| (hypot(m.ns - ns, m.ew - ew), m.name.as_str()))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let coords = coords_text_f64((ns, ew));
    match (nearest, name) {
        (Some((away, mark)), _) if away <= THERE => format!("{mark} ({coords})"),
        (_, Some(name)) => format!("{name} ({coords})"),
        (Some((away, mark)), None) if away <= NEAR => format!("Near {mark} ({coords})"),
        _ => coords,
    }
}

#[cfg(test)]
#[path = "spell_places_tests.rs"]
mod tests;
