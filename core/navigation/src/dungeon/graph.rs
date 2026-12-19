//! The cell graph RynthAi's dungeon patrol walks (`DungeonPathfinder.BuildGraph`): every interior
//! cell of a landblock, joined to the cells it shares a portal with. The visible-cell lists are
//! kept apart and never walked, since a cell can see through one doorway into the next.

use std::collections::BTreeMap;

use pyreal_physics::DungeonCell;
use pyreal_primitives::num::math::{atan2, hypot};

/// One cell of the graph (`DungeonNavNode`).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The full cell id.
    pub cell: u32,
    /// The cell's origin in the landblock's space.
    pub x: f64,
    pub y: f64,
    pub z: f32,
    /// The cells through this one's portals, full ids, in portal order. Never this cell.
    pub neighbors: Vec<u32>,
    /// The cells seen from this one, full ids, this one left out; `None` for a graph built by
    /// hand. What the server sends the client from this cell, never walked.
    pub visible: Option<Vec<u32>>,
    /// A cell of the floor map's graph ([`super::floor_patrol`]): its neighbours are the cells its
    /// floor joins, so none of them is a drop, whatever the two origins' heights say (`OnFloor`).
    pub on_floor: bool,
}

/// A landblock's cells by id. Ordered, so every walk over it goes in cell order as RynthAi's
/// does over its dictionary.
pub type Graph = BTreeMap<u32, Node>;

/// The low words of an interior cell.
const fn interior(lo: u16) -> bool {
    lo >= 0x0100 && lo <= 0xFFFD
}

/// The graph of a landblock's interior cells (`BuildGraph`).
#[must_use]
pub fn build_graph(block: u16, cells: &[DungeonCell]) -> Graph {
    let base = u32::from(block) << 16;
    let mut nodes = Graph::new();
    for c in cells {
        let id = c.id.0;
        let neighbors = c
            .portals
            .iter()
            .filter(|&&lo| interior(lo))
            .map(|&lo| base | u32::from(lo))
            .filter(|&n| n != id)
            .collect();
        let visible = c
            .visible
            .iter()
            .filter(|&&lo| interior(lo))
            .map(|&lo| base | u32::from(lo))
            .filter(|&n| n != id)
            .collect();
        nodes.insert(
            id,
            Node {
                cell: id,
                x: f64::from(c.frame.origin.x),
                y: f64::from(c.frame.origin.y),
                z: c.frame.origin.z,
                neighbors,
                visible: Some(visible),
                on_floor: false,
            },
        );
    }
    nodes
}

/// Above this slope (degrees) a join between two cells is a drop, not a ramp (`DropAngleDeg`).
const DROP_ANGLE_DEG: f64 = 45.0;

/// The join between `a` and `b` is a drop a body cannot walk (`IsDropEdge`): a rise of half a
/// metre and more that is near straight down, or steeper than 45 degrees.
#[must_use]
pub fn is_drop_edge(a: &Node, b: &Node) -> bool {
    if a.on_floor && b.on_floor {
        return false; // the floor map joined them
    }
    let dz = f64::from((b.z - a.z).abs());
    if dz < 0.5 {
        return false;
    }
    let horiz = hypot(b.x - a.x, b.y - a.y);
    if horiz < 1.0 {
        return true;
    }
    atan2(dz, horiz).to_degrees() > DROP_ANGLE_DEG
}

/// The cell whose origin is nearest `(x, y)`, preferring those within 8 m of `z` when `z` is
/// given (`NearestCell`); `None` for an empty graph.
#[must_use]
pub fn nearest_cell(graph: &Graph, x: f64, y: f64, z: Option<f32>) -> Option<u32> {
    const Z_BAND: f32 = 8.0;
    let mut best_2d: Option<(f64, u32)> = None;
    let mut best_z: Option<(f64, u32)> = None;
    for n in graph.values() {
        let d = (n.x - x).powi(2) + (n.y - y).powi(2);
        if best_2d.is_none_or(|(b, _)| d < b) {
            best_2d = Some((d, n.cell));
        }
        if let Some(z) = z {
            if (n.z - z).abs() <= Z_BAND && best_z.is_none_or(|(b, _)| d < b) {
                best_z = Some((d, n.cell));
            }
        }
    }
    best_z.or(best_2d).map(|(_, c)| c)
}
