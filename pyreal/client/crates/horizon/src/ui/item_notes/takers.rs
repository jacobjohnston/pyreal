//! Where the people who take an item for a reward stand, for the links in the examine window: the
//! nearest person of a name, or the way into the dungeon they are in.

use std::ops::Range;

use pyreal_primitives::EraId;

use super::{ItemNotes, TurnIn};
use crate::ui::panels::map::{spot_in, Place, Underground};
use crate::ui::waypoint::Waypoint;

/// One spot to send the player to for a person.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// The person's own name.
    pub who: String,
    pub ns: f64,
    pub ew: f64,
    /// The dungeon they are in, whose entrance the spot is.
    pub inside: Option<String>,
}

impl Way {
    /// The waypoint it sets.
    #[must_use]
    pub fn waypoint(&self) -> Waypoint {
        Waypoint {
            ns: self.ns,
            ew: self.ew,
            name: Some(self.inside.as_ref().unwrap_or(&self.who).clone()),
        }
    }

    /// What its tooltip says, for one of `of` spots, `nearest` when they were told apart.
    #[must_use]
    pub fn says(&self, of: usize, nearest: bool, followed: bool) -> Vec<String> {
        let mut out = Vec::new();
        if self.inside.is_some() {
            out.push(format!("{} is inside.", self.who));
        }
        if of > 1 {
            let which = if nearest { "The nearest" } else { "One" };
            out.push(format!("{which} of {of}."));
        }
        out.push(
            match (followed, &self.inside) {
                (true, _) => "This is your waypoint.",
                (false, None) => "Click to set a waypoint here.",
                (false, Some(_)) => "Click to set a waypoint at the entrance.",
            }
            .to_owned(),
        );
        out
    }
}

/// The ways to each name of a turn-in, worked out once for an item.
#[derive(Debug, Default)]
pub struct TakerWays {
    /// The era, the item's class, whether the game's data was there, and how many places the map
    /// had.
    made_for: Option<((EraId, u32, bool), usize)>,
    /// By name: where it stands in the line, and the spots.
    ways: Vec<(Range<usize>, Vec<Way>)>,
}

impl TakerWays {
    /// Keeps to `item`, the era, its class and whether the game's data is there, whose line is
    /// `line`.
    pub fn follow(
        &mut self,
        notes: &ItemNotes,
        item: (EraId, u32, bool),
        line: &TurnIn,
        places: &[Place],
        underground: Underground<'_>,
    ) {
        let made_for = Some((item, places.len()));
        if self.made_for == made_for {
            return;
        }
        self.made_for = made_for;
        self.ways = line
            .takers
            .iter()
            .map(|(at, classes)| {
                let mut ways: Vec<Way> = Vec::new();
                for (who, cell, x, y) in classes.iter().flat_map(|c| notes.stands(*c)) {
                    let way = way(who, (cell, x, y), places, underground);
                    if let Some(way) = way.filter(|w| !ways.contains(w)) {
                        ways.push(way);
                    }
                }
                (at.clone(), ways)
            })
            .collect();
    }

    /// Each name with somewhere to go: where it stands in the line, the way nearest `here` (the
    /// first with no `here`), and how many there are.
    pub fn links(
        &self,
        here: Option<(f64, f64)>,
    ) -> impl Iterator<Item = (Range<usize>, &Way, usize)> {
        self.ways.iter().filter_map(move |(at, ways)| {
            let way = match here {
                Some(here) => ways.iter().min_by(|a, b| {
                    let off = |w: &Way| w.waypoint().way_from(here).1;
                    off(a).total_cmp(&off(b))
                }),
                None => ways.first(),
            };
            Some((at.clone(), way?, ways.len()))
        })
    }
}

/// The way to someone at `x`, `y` metres into the landblock of `cell`: there on the land or in a
/// building, and to the entrance of a dungeon. `None` for a dungeon the map has no way into.
fn way(
    who: &str,
    (cell, x, y): (u32, f32, f32),
    places: &[Place],
    underground: Underground<'_>,
) -> Option<Way> {
    let block = |cell: u32| cell >> 16;
    let into = places.iter().find(|p| {
        p.to.is_some_and(|to| to.cell.0 & 0xFFFF >= 0x100 && block(to.cell.0) == block(cell))
            // A door within the same landblock is a building's.
            && p.at.is_none_or(|at| block(at.cell.0) != block(cell))
    });
    // With no word of the room, one something leads into is a dungeon's.
    let below = cell & 0xFFFF >= 0x100 && underground(cell).unwrap_or(into.is_some());
    let (ns, ew, inside) = if below {
        let door = into?;
        (door.ns, door.ew, Some(door.name.clone()))
    } else {
        let (ns, ew) = spot_in(cell, x, y);
        (ns, ew, None)
    };
    Some(Way {
        who: who.to_owned(),
        ns,
        ew,
        inside,
    })
}
