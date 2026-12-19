//! The harmful spots each world's server places indoors: lava and acid sheets, hot and cold air,
//! gas clouds, fire vents, mana fields and the pressure plates that cast a harmful spell. Pyreal's
//! own. Each list in `data/hazards-*.tsv` is one world database's, named in its header, and
//! serves every server that plays that database ([`HazardWorld`]). To regenerate one, dump the
//! world's pack (`empyrean-import fetch --world <name> --pack`, or `empyrean-import ac1999
//! --target source`) with `empyrean-world-db rows <world.pack> <folder>`, then run
//! `hazard_map <folder> <the era's dats> <list> <world> [--gdle]`
//! (`tools/engine-view/examples/hazard_map.rs`; `--gdle` for AC1999).
//!
//! What a world teaches the player is kept beside the lists ([`LearnedHazards`]): the lava and acid
//! sheets seen, and the places a hot spot hurt the character, told by its own hurt line
//! (`data/hazard-hurt-lines.tsv`, written with `hazard_map --talk`).
//!
//! A spot reaching [`FLOOR_REACH`] or more covers its cell and is walked as a lava or acid floor
//! is. A smaller one is a circle the patrol keeps out of, like a portal's.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use pyreal_primitives::EraId;

use super::portals::PatrolPortal;

/// How far a spot reaches before it counts as covering its cell, metres.
pub const FLOOR_REACH: f64 = 3.0;

/// How much wider than a spot's own reach its keep-out circle is: the body and some slack.
pub const SPOT_CLEARANCE: f64 = 0.75;

/// How much further than a spot's keep-out circle a walk on the floor map goes round it, metres:
/// with room, and where there is less. The circle's edge is where a plate fires, and a leg pulled
/// straight over the map's spots can lie a third of a metre inside what its spots keep out of.
pub const FLOOR_BERTH: [f64; 2] = [1.0, 0.7];

/// How far a hurt learned at the character's place reaches, metres.
pub const HURT_REACH: f64 = 1.0;

/// One harmful spot the server places.
#[derive(Debug, Clone, PartialEq)]
pub struct KnownHazard {
    pub cell: u32,
    /// Its origin, metres in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// How far it reaches level from its origin, metres.
    pub radius: f64,
    /// What it does: a damage type (`acid`, `fire`, `cold`, `mana` and so on) or `spell`.
    pub kind: String,
    pub wcid: u32,
    pub name: String,
}

impl KnownHazard {
    /// Whether it covers its cell ([`FLOOR_REACH`]).
    #[must_use]
    pub fn covers_cell(&self) -> bool {
        self.radius >= FLOOR_REACH
    }
}

/// The rows of one list, `#` lines skipped.
fn parse(text: &str) -> Vec<KnownHazard> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [cell, x, y, z, radius, kind, wcid, name] = f[..] else {
                return None;
            };
            Some(KnownHazard {
                cell: u32::from_str_radix(cell.trim_start_matches("0x"), 16).ok()?,
                x: x.parse().ok()?,
                y: y.parse().ok()?,
                z: z.parse().ok()?,
                radius: radius.parse().ok()?,
                kind: kind.to_owned(),
                wcid: wcid.parse().ok()?,
                name: name.to_owned(),
            })
        })
        .collect()
}

/// Which list a world's server places its spots by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HazardWorld {
    Launch,
    Infiltration,
    /// The end of retail, and a world of unknown era.
    #[default]
    Eor,
    /// The AC1999 server, which speaks the November 1999 client's protocol.
    Ac1999,
}

impl HazardWorld {
    /// The list for a world of `era`, or AC1999's when it speaks the 1999 protocol.
    #[must_use]
    pub fn of(era: EraId, wire_1999: bool) -> Self {
        match era {
            _ if wire_1999 => Self::Ac1999,
            EraId::Launch => Self::Launch,
            EraId::Infiltration => Self::Infiltration,
            EraId::Eor => Self::Eor,
        }
    }
}

/// Every harmful spot `world`'s server places indoors, in cell order.
#[must_use]
pub fn known_hazards(world: HazardWorld) -> &'static [KnownHazard] {
    static LAUNCH: OnceLock<Vec<KnownHazard>> = OnceLock::new();
    static INFILTRATION: OnceLock<Vec<KnownHazard>> = OnceLock::new();
    static EOR: OnceLock<Vec<KnownHazard>> = OnceLock::new();
    static AC1999: OnceLock<Vec<KnownHazard>> = OnceLock::new();
    match world {
        HazardWorld::Launch => {
            LAUNCH.get_or_init(|| parse(include_str!("../../data/hazards-launch.tsv")))
        }
        HazardWorld::Infiltration => {
            INFILTRATION.get_or_init(|| parse(include_str!("../../data/hazards-infiltration.tsv")))
        }
        HazardWorld::Eor => EOR.get_or_init(|| parse(include_str!("../../data/hazards-eor.tsv"))),
        HazardWorld::Ac1999 => {
            AC1999.get_or_init(|| parse(include_str!("../../data/hazards-ac1999.tsv")))
        }
    }
}

/// The spots of landblock `block`: the server's list's, then those learned.
fn in_block(
    world: HazardWorld,
    learned: &[KnownHazard],
    block: u16,
) -> impl Iterator<Item = &KnownHazard> {
    known_hazards(world)
        .iter()
        .chain(learned)
        .filter(move |h| h.cell >> 16 == u32::from(block))
}

/// The cells of `block` a spot covers, walked as lava or acid floors are.
#[must_use]
pub fn floor_cells(world: HazardWorld, learned: &[KnownHazard], block: u16) -> BTreeSet<u32> {
    in_block(world, learned, block)
        .filter(|h| h.covers_cell())
        .map(|h| h.cell)
        .collect()
}

/// A cell a spot covers, as the box round its upward floors in the landblock's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorBox {
    pub cell: u32,
    /// Its lowest south-west corner and its highest north-east one.
    pub low: pyreal_primitives::Vec3,
    pub high: pyreal_primitives::Vec3,
}

/// The [`floor_cells`] of `block` as boxes round their floors, each cell's collision geometry from
/// `cell`. `None` while any of them has none; a cell with no upward floor is left out.
pub fn floor_boxes(
    world: HazardWorld,
    learned: &[KnownHazard],
    block: u16,
    cell: impl Fn(
        pyreal_primitives::CellId,
    ) -> Option<std::sync::Arc<pyreal_physics::source::EnvCellGeometry>>,
) -> Option<Vec<FloorBox>> {
    use pyreal_primitives::Vec3;
    let mut out = Vec::new();
    for id in floor_cells(world, learned, block) {
        let geometry = cell(pyreal_primitives::CellId(id))?;
        let mut low = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
        let mut high = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
        for p in &geometry.physics_polygons {
            let placed: Vec<Vec3> = p
                .vertices
                .iter()
                .map(|&v| pyreal_primitives::frame::localtoglobal(&geometry.frame, v))
                .collect();
            if !super::geometry::is_upward_floor(&placed) {
                continue;
            }
            for v in placed {
                low = Vec3::new(low.x.min(v.x), low.y.min(v.y), low.z.min(v.z));
                high = Vec3::new(high.x.max(v.x), high.y.max(v.y), high.z.max(v.z));
            }
        }
        if low.x <= high.x {
            out.push(FloorBox {
                cell: id,
                low,
                high,
            });
        }
    }
    Some(out)
}

/// The smaller spots of `block`, each a circle the patrol keeps out of.
#[must_use]
pub fn spots(world: HazardWorld, learned: &[KnownHazard], block: u16) -> Vec<PatrolPortal> {
    in_block(world, learned, block)
        .filter(|h| !h.covers_cell())
        .map(|h| PatrolPortal {
            id: 0,
            name: h.name.clone(),
            cell: h.cell,
            x: h.x,
            y: h.y,
            z: h.z,
            radius: h.radius + SPOT_CLEARANCE,
            trap: true,
        })
        .collect()
}

/// The kind of hot spot a chat line says hurt the character: `fire` for "You suffer 12 damage
/// from the liquid magma!". `None` for any other line.
#[must_use]
pub fn hurt_kind(line: &str) -> Option<&'static str> {
    /// A hurt line's kind and its words before and after the damage (`None`: no damage told).
    type Hurt = (&'static str, &'static str, Option<&'static str>);
    static LINES: OnceLock<Vec<Hurt>> = OnceLock::new();
    let lines = LINES.get_or_init(|| {
        include_str!("../../data/hazard-hurt-lines.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let (kind, text) = l.split_once('\t')?;
                Some(match text.split_once("%i") {
                    Some((before, after)) => (kind, before, Some(after)),
                    None => (kind, text, None),
                })
            })
            .collect()
    });
    let line = line.trim();
    lines.iter().find_map(|&(kind, before, after)| {
        let hurt = match after {
            None => line == before,
            Some(after) => line
                .strip_prefix(before)
                .and_then(|rest| rest.strip_suffix(after))
                .is_some_and(|n| {
                    !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == ',')
                }),
        };
        hurt.then_some(kind)
    })
}

/// The spots a world taught the player, kept in its own server folder: the lava and acid sheets
/// seen, and the places a hot spot hurt the character. Pyreal's own.
#[derive(Debug, Clone, Default)]
pub struct LearnedHazards {
    rows: Vec<KnownHazard>,
    version: u32,
}

impl LearnedHazards {
    /// The spots a file of learned spots holds, read as the lists are.
    #[must_use]
    pub fn read(text: &str) -> Self {
        Self {
            rows: parse(text),
            version: 0,
        }
    }

    /// The file's text: a header, then a row a spot in the lists' columns.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::from(
            "# The harmful spots this world taught Pyreal: sheets seen and places a hot spot hurt.\n\
             # cell\tx\ty\tz\tradius\tkind\twcid\tname\n",
        );
        for h in &self.rows {
            text.push_str(&format!(
                "0x{:08X}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{}\t{}\t{}\n",
                h.cell, h.x, h.y, h.z, h.radius, h.kind, h.wcid, h.name
            ));
        }
        text
    }

    #[must_use]
    pub fn rows(&self) -> &[KnownHazard] {
        &self.rows
    }

    /// Goes up with every spot learned.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }

    /// Learns `h`, a spot in a dungeon cell, unless `world`'s list or a spot learned already
    /// reaches its origin. Whether it was new.
    pub fn learn(&mut self, world: HazardWorld, h: KnownHazard) -> bool {
        if h.cell & 0xFFFF < 0x100 {
            return false;
        }
        let known = known_hazards(world).iter().chain(&self.rows).any(|k| {
            k.cell == h.cell
                && pyreal_primitives::num::math::hypot(k.x - h.x, k.y - h.y)
                    <= (k.radius + SPOT_CLEARANCE).max(HURT_REACH)
        });
        if known {
            return false;
        }
        self.rows.push(h);
        self.version = self.version.wrapping_add(1);
        true
    }
}

#[cfg(test)]
#[path = "known_hazards_tests.rs"]
mod tests;
