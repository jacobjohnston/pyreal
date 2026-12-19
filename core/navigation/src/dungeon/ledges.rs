//! Ledges, ported from RynthAi's `DungeonPathfinder.Ledges.cs`. A ledge is an opening between two
//! cells whose floors, just inside it on either side, are more than 1.5 m apart. The game won't
//! walk a body off one (it slides along the edge, only a jump goes over) and nobody walks up one.
//! The map closes every ledge in the graph both ways, as if it were a wall, so every walk laid on
//! it goes round by the stairs. A ledge whose closing would cut cells off from the rest is the
//! only way on and stays open, unless all it alone leads to is air with no floor of its own to
//! stand on.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

use super::geometry::{edge_key, Doorway, DungeonGeometry};
use super::graph::{is_drop_edge, Graph};

/// Floors this far apart across an opening make it a ledge, well above a stair's step
/// (`LedgeMeters`).
pub const LEDGE_METERS: f64 = 1.5;
/// The floor is looked for this far inside the opening on each side, the first that has one
/// (`LedgeInsets`).
const LEDGE_INSETS: [f64; 3] = [0.6, 1.0, 1.5];
/// ... at these heights from the opening's lowest vertex (`LedgeZRefs`).
const LEDGE_Z_REFS: [f64; 7] = [0.0, 3.0, -3.0, 6.0, -6.0, 12.0, -12.0];
/// ... and, for a cell with no floor there, below the opening only (`LedgeDownRefs`).
const LEDGE_DOWN_REFS: [f64; 7] = [0.0, -3.0, -6.0, -9.0, -12.0, -15.0, -18.0];
/// Half the 3 m between two of those heights, so every height below the opening is looked at
/// (`LedgeDownBand`).
const LEDGE_DOWN_BAND: f64 = 1.5;
/// The jump-down's step between floors looked at, from `DungeonPathfinder.Jumps.cs`
/// (`JumpDownStep`).
pub const JUMP_DOWN_STEP: f64 = 3.0;

/// An opening whose floors on either side are more than [`LEDGE_METERS`] apart
/// (`DungeonLedge`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DungeonLedge {
    pub high: u32,
    pub low: u32,
    /// How far the low floor is under the high one.
    pub step: f64,
    /// The opening's centre at floor level.
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Every ledge of the dungeon: each pair of cells joined by an opening whose floors just inside
/// it differ by more than [`LEDGE_METERS`], one entry a pair (`FindLedges`).
#[must_use]
pub fn find_ledges(graph: &Graph, geo: &DungeonGeometry) -> Vec<DungeonLedge> {
    let mut list = Vec::new();
    // ORDER-OK: lookup only.
    let mut seen = HashSet::new();
    let lowest = lowest_look(graph);
    for n in graph.values() {
        for &nb in &n.neighbors {
            if !graph.contains_key(&nb) || !seen.insert(edge_key(n.cell, nb)) {
                continue;
            }
            let Some(d) = geo.try_get_doorway(n.cell, nb) else {
                continue;
            };
            let (nx, ny) = d.normal_from(n.cell); // out of n, into nb
            let ha = floor_inside(geo, n.cell, d, -nx, -ny, lowest);
            let hb = floor_inside(geo, nb, d, nx, ny, lowest);
            let (Some(a), Some(b)) = (ha, hb) else {
                continue;
            };
            if (a - b).abs() <= LEDGE_METERS {
                continue;
            }
            list.push(if a > b {
                DungeonLedge {
                    high: n.cell,
                    low: nb,
                    step: a - b,
                    x: d.x,
                    y: d.y,
                    z: d.z,
                }
            } else {
                DungeonLedge {
                    high: nb,
                    low: n.cell,
                    step: b - a,
                    x: d.x,
                    y: d.y,
                    z: d.z,
                }
            });
        }
    }
    list
}

/// As deep as a look for a floor under an opening goes, under every cell of the graph
/// (`LowestLook`).
#[must_use]
pub fn lowest_look(graph: &Graph) -> f64 {
    graph
        .values()
        .map(|n| f64::from(n.z))
        .reduce(f64::min)
        .map_or(0.0, |z| z - 2.0 * JUMP_DOWN_STEP)
}

/// The floor just inside the opening on the cell's side, its own or, with none, any under it,
/// looked for as deep as `lowest` (NaN keeps to the 18 m of the down heights) (`FloorInside`).
fn floor_inside(
    geo: &DungeonGeometry,
    cell: u32,
    d: &Doorway,
    ux: f64,
    uy: f64,
    lowest: f64,
) -> Option<f64> {
    for inset in LEDGE_INSETS {
        let (x, y) = (d.x + ux * inset, d.y + uy * inset);
        for dz in LEDGE_Z_REFS {
            if let Some(h) = geo.try_cell_floor_height(cell, x, y, d.z + dz) {
                return Some(h);
            }
        }
    }
    // A cell with no floor of its own there, the air of a tall room the opening looks into: the
    // floor under that side, whichever cell it is. Only under it, as a level above is no floor
    // to land on.
    for inset in LEDGE_INSETS {
        let (x, y) = (d.x + ux * inset, d.y + uy * inset);
        for dz in LEDGE_DOWN_REFS {
            if let Some(h) = geo.try_floor_height(x, y, d.z + dz, LEDGE_DOWN_BAND) {
                if h <= d.z + 0.6 {
                    return Some(h);
                }
            }
        }
    }
    if lowest.is_nan() {
        return None;
    }
    // Nothing within 18 m at any inset: deeper, only then, so the floors found before are found
    // as before.
    for inset in LEDGE_INSETS {
        let (x, y) = (d.x + ux * inset, d.y + uy * inset);
        let mut z = d.z + LEDGE_DOWN_REFS[LEDGE_DOWN_REFS.len() - 1] - JUMP_DOWN_STEP;
        while z >= lowest {
            if let Some(h) = geo.try_floor_height(x, y, z, LEDGE_DOWN_BAND) {
                if h <= d.z + 0.6 {
                    return Some(h);
                }
            }
            z -= JUMP_DOWN_STEP;
        }
    }
    None
}

/// Removes every link from `a` to `b`, returning how many there were (`RemoveAll`).
pub fn remove_links(graph: &mut Graph, a: u32, b: u32) -> usize {
    graph.get_mut(&a).map_or(0, |n| {
        let before = n.neighbors.len();
        n.neighbors.retain(|&c| c != b);
        before - n.neighbors.len()
    })
}

/// Closes each ledge in `graph`, both ways, unless that leaves its two cells with no other way
/// between them. Those are returned as kept, the only way on, with how many were closed
/// (`CloseLedges`). With `has_floor`, a ledge into air is closed even then: when nothing it alone
/// leads to has a floor of its own it leads nowhere to walk. The kept ones are then looked at
/// again until none closes, as closing a later ledge can leave an earlier one leading only to air.
pub fn close_ledges(
    graph: &mut Graph,
    ledges: &[DungeonLedge],
    has_floor: Option<&dyn Fn(u32) -> bool>,
) -> (Vec<DungeonLedge>, usize) {
    let (mut kept, mut closed) = close_ledges_once(graph, ledges, has_floor);
    while has_floor.is_some() && !kept.is_empty() {
        let (again, more) = close_ledges_once(graph, &kept, has_floor);
        kept = again;
        closed += more;
        if more == 0 {
            break;
        }
    }
    (kept, closed)
}

/// One pass of [`close_ledges`] over `ledges`.
fn close_ledges_once(
    graph: &mut Graph,
    ledges: &[DungeonLedge],
    has_floor: Option<&dyn Fn(u32) -> bool>,
) -> (Vec<DungeonLedge>, usize) {
    let mut closed = 0;
    let mut kept = Vec::new();
    for l in ledges {
        if !graph.contains_key(&l.high) || !graph.contains_key(&l.low) {
            continue;
        }
        let hi_links = remove_links(graph, l.high, l.low);
        let lo_links = remove_links(graph, l.low, l.high);
        if hi_links + lo_links == 0 {
            continue;
        }
        if linked(graph, l.high, l.low) {
            closed += 1;
            continue;
        }
        if let Some(hf) = has_floor {
            if !walked(graph, l.low).into_iter().any(hf) {
                closed += 1; // only air beyond it
                continue;
            }
        }
        // The only way between them: put it back.
        if let Some(hi) = graph.get_mut(&l.high) {
            for _ in 0..hi_links.max(1) {
                hi.neighbors.push(l.low);
            }
        }
        if let Some(lo) = graph.get_mut(&l.low) {
            for _ in 0..lo_links.max(1) {
                lo.neighbors.push(l.high);
            }
        }
        kept.push(*l);
    }
    (kept, closed)
}

/// Every cell a walk with no drop edges reaches from `a`, `a` included (`Walked`).
fn walked(graph: &Graph, a: u32) -> Vec<u32> {
    let mut order = vec![a];
    // ORDER-OK: lookup only, the order is in `order`.
    let mut seen = HashSet::from([a]);
    let mut queue = VecDeque::from([a]);
    while let Some(c) = queue.pop_front() {
        let Some(n) = graph.get(&c) else {
            continue;
        };
        for &nb in &n.neighbors {
            if let Some(o) = graph.get(&nb) {
                if !is_drop_edge(n, o) && seen.insert(nb) {
                    order.push(nb);
                    queue.push_back(nb);
                }
            }
        }
    }
    order
}

/// `a` and `b` are joined by a walk with no drop edges (`Linked`).
fn linked(graph: &Graph, a: u32, b: u32) -> bool {
    // ORDER-OK: lookup only.
    let mut seen = HashSet::from([a]);
    let mut queue = VecDeque::from([a]);
    while let Some(c) = queue.pop_front() {
        if c == b {
            return true;
        }
        let Some(n) = graph.get(&c) else {
            continue;
        };
        for &nb in &n.neighbors {
            if let Some(o) = graph.get(&nb) {
                if !is_drop_edge(n, o) && seen.insert(nb) {
                    queue.push_back(nb);
                }
            }
        }
    }
    false
}

/// The map's step that takes the ledges out of `graph`, returning the line for the build log, or
/// `None` when there are none (`CloseLedgesOf`, whose line RynthAi keeps in `LedgeNote`).
pub fn close_ledges_of(graph: &mut Graph, geo: &DungeonGeometry) -> Option<String> {
    let ledges = find_ledges(graph, geo);
    if ledges.is_empty() {
        return None;
    }
    // ORDER-OK: lookup only.
    let room = std::cell::RefCell::new(HashMap::new());
    let has_floor = |c: u32| {
        *room
            .borrow_mut()
            .entry(c)
            .or_insert_with(|| geo.has_room_to_stand(c))
    };
    let (kept, closed) = close_ledges(graph, &ledges, Some(&has_floor));
    let mut note = format!(
        "{} ledge(s) (floors over {} m apart across an opening): {} closed, walked round",
        ledges.len(),
        LEDGE_METERS,
        closed
    );
    if !kept.is_empty() {
        let list: Vec<String> = kept
            .iter()
            .take(6)
            .map(|k| format!("{:08X}>{:08X} {:.1} m", k.high, k.low, k.step))
            .collect();
        let _ = write!(
            note,
            "; {} left open, the only way on (a jump down is needed): {}",
            kept.len(),
            list.join(", ")
        );
    }
    Some(note)
}

#[cfg(test)]
mod tests {
    //! `LedgeTests.cs`: a high room and a low room 6 m under it joined by a ledge, with stairs
    //! round and without. The retail-data test of Thread 0x0192 is left to a later port.

    use std::collections::{HashMap, VecDeque};

    use pyreal_primitives::Vec3;

    use super::*;
    use crate::dungeon::graph::Node;

    fn v(x: f64, y: f64, z: f64) -> Vec3 {
        #[allow(clippy::cast_possible_truncation)]
        Vec3::new(x as f32, y as f32, z as f32)
    }

    struct Dungeon {
        graph: Graph,
        portals: Vec<(u32, Vec<Vec3>)>,
        floors: Vec<(u32, Vec<Vec3>)>,
        next: u32,
    }

    impl Dungeon {
        fn cell(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> u32 {
            let id = self.next;
            self.next += 1;
            #[allow(clippy::cast_possible_truncation)]
            self.graph.insert(
                id,
                Node {
                    cell: id,
                    x: (x0 + x1) / 2.0,
                    y: (y0 + y1) / 2.0,
                    z: z as f32,
                    neighbors: Vec::new(),
                    visible: None,
                    on_floor: false,
                },
            );
            self.floors.push((
                id,
                vec![v(x0, y0, z), v(x1, y0, z), v(x1, y1, z), v(x0, y1, z)],
            ));
            id
        }

        fn open(&mut self, a: u32, b: u32, q: Vec<Vec3>) {
            self.graph.get_mut(&a).unwrap().neighbors.push(b);
            self.graph.get_mut(&b).unwrap().neighbors.push(a);
            let mut rev = q.clone();
            rev.reverse();
            self.portals.push((a, q));
            self.portals.push((b, rev));
        }

        fn quad(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Vec<Vec3> {
            vec![
                v(x0, y0, z),
                v(x1, y1, z),
                v(x1, y1, z + 3.0),
                v(x0, y0, z + 3.0),
            ]
        }

        fn open_x(&mut self, a: u32, b: u32, x: f64, y0: f64, y1: f64, z: f64) {
            self.open(a, b, Self::quad(x, y0, x, y1, z));
        }

        fn open_y(&mut self, a: u32, b: u32, y: f64, x0: f64, x1: f64, z: f64) {
            self.open(a, b, Self::quad(x0, y, x1, y, z));
        }

        fn geo(&self) -> DungeonGeometry {
            DungeonGeometry::build(&self.graph, &self.portals, &self.floors, &[])
        }
    }

    /// A high room (floor 0) south of a low room (floor -6), a ledge between them, and with
    /// stairs a way round east: six 1 m steps down, then a corridor back west.
    fn build(stairs: bool) -> (Dungeon, u32, u32) {
        let mut d = Dungeon {
            graph: Graph::new(),
            portals: Vec::new(),
            floors: Vec::new(),
            next: 0x7E7E_0100,
        };
        let high = d.cell(0.0, 0.0, 10.0, 10.0, 0.0);
        let low = d.cell(0.0, 10.0, 10.0, 20.0, -6.0);
        d.open_y(high, low, 10.0, 3.0, 7.0, 0.0);
        if stairs {
            let mut prev = high;
            let mut x = 10.0;
            for i in 1..=6 {
                let z = -f64::from(i);
                let step = d.cell(x, 2.0, x + 3.0, 8.0, z);
                d.open_x(prev, step, x, 2.0, 8.0, z + 1.0);
                prev = step;
                x += 3.0;
            }
            let up = d.cell(x - 3.0, 8.0, x, 20.0, -6.0);
            d.open_y(prev, up, 8.0, x - 3.0, x, -6.0);
            let corr = d.cell(10.0, 12.0, x - 3.0, 18.0, -6.0);
            d.open_x(corr, up, x - 3.0, 12.0, 18.0, -6.0);
            d.open_x(low, corr, 10.0, 12.0, 18.0, -6.0);
        }
        (d, high, low)
    }

    /// The cells of the fewest-cell walk from `a` to `b`, both included (`FindPath`'s count).
    fn path_len(graph: &Graph, a: u32, b: u32) -> usize {
        let mut prev: HashMap<u32, u32> = HashMap::from([(a, a)]);
        let mut queue = VecDeque::from([a]);
        while let Some(c) = queue.pop_front() {
            if c == b {
                let mut n = 1;
                let mut at = b;
                while at != a {
                    at = prev[&at];
                    n += 1;
                }
                return n;
            }
            for &nb in &graph[&c].neighbors {
                if graph.contains_key(&nb) && !prev.contains_key(&nb) {
                    prev.insert(nb, c);
                    queue.push_back(nb);
                }
            }
        }
        0
    }

    #[test]
    fn ledge_with_stairs() {
        let (mut d, high, low) = build(true);
        let geo = d.geo();
        let ledges = find_ledges(&d.graph, &geo);
        assert_eq!(ledges.len(), 1, "one ledge, the 1 m stairs are none");
        assert!(ledges[0].high == high && ledges[0].low == low);
        assert!(
            (ledges[0].step - 6.0).abs() <= 0.01,
            "6 m ({})",
            ledges[0].step
        );
        assert_eq!(
            path_len(&d.graph, high, low),
            2,
            "before, straight over the ledge"
        );
        let (kept, closed) = close_ledges(&mut d.graph, &ledges, None);
        assert_eq!(closed, 1);
        assert!(kept.is_empty());
        assert!(
            !d.graph[&high].neighbors.contains(&low) && !d.graph[&low].neighbors.contains(&high)
        );
        let n = path_len(&d.graph, high, low);
        assert!(n > 8, "after, down the stairs and round ({n} cells)");
    }

    #[test]
    fn ledge_only_way() {
        let (mut d, high, low) = build(false);
        let geo = d.geo();
        let ledges = find_ledges(&d.graph, &geo);
        assert_eq!(ledges.len(), 1);
        let (kept, closed) = close_ledges(&mut d.graph, &ledges, None);
        assert_eq!(closed, 0);
        assert_eq!(kept.len(), 1, "the only way on");
        assert!(d.graph[&high].neighbors.contains(&low) && d.graph[&low].neighbors.contains(&high));
        let note = close_ledges_of(&mut d.graph, &geo).expect("a note");
        assert!(
            note.starts_with("1 ledge(s)") && note.contains("0 closed"),
            "{note}"
        );
        assert!(note.contains("7E7E0100>7E7E0101 6.0 m"), "{note}");
    }
}
