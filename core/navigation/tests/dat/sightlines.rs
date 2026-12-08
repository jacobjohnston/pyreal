//! Lines of sight through real dungeon cells, checked against the walkable grid, and the rooms
//! a patrol visits, in each era's dats.
//!
//! A line of sight is the client's own sweep through the physics world (the cells' walls and
//! floors and the statics in them). The walkable grid is the planner's region of standing places.
//! Where the grid has floor the whole way at the line's height, nothing but an object stands in
//! between; where a stretch of the line has no floor within a body's height, a wall does.

use std::sync::Arc;

use pyreal_client_runtime::flight::Flight;
use pyreal_client_runtime::sight::Sight;
use pyreal_navigation::{Region, RoomBuild, RoomGraph};
use pyreal_primitives::{CellId, Frame, ObjectId, Position, Quat, Vec3};

use crate::common::*;

/// How high above the floor a line of sight is looked along, metres.
const EYE: f32 = 1.0;

/// The step the grid is read at along a line, metres.
const STEP: f32 = 0.25;

/// What the grid says lies along a line between two places on one floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Along {
    /// Floor a body stands on the whole way.
    Clear,
    /// A stretch with no floor within a body's height: a wall.
    Wall,
    /// Floor the whole way, a stretch of it kept from a body only by a static object.
    Object,
    /// Something else (the edge of a floor, a step, a ledge).
    Unsure,
}

/// What the grid says lies between region places `a` and `b`.
pub fn along(region: &Region, a: u32, b: u32) -> Along {
    let (pa, pb) = (region.node_point(a), region.node_point(b));
    let length = ((pb.x - pa.x).powi(2) + (pb.y - pa.y).powi(2)).sqrt();
    let steps = pyreal_primitives::num::floor_to_i32(length / STEP).max(1);
    let s = region.spacing();
    let mut wall_run = 0;
    let mut longest_wall = 0;
    let mut object = false;
    let mut unsure = false;
    for k in 0..=steps {
        #[allow(clippy::cast_precision_loss)]
        let t = k as f32 / steps as f32;
        let p = Vec3::new(
            pa.x + (pb.x - pa.x) * t,
            pa.y + (pb.y - pa.y) * t,
            pa.z + (pb.z - pa.z) * t,
        );
        let ix = pyreal_primitives::num::floor_to_i32(p.x / s + 0.5);
        let iy = pyreal_primitives::num::floor_to_i32(p.y / s + 0.5);
        let mut floor = false;
        let mut any = false;
        let mut clear = false;
        let mut by_static = false;
        for i in region.column(ix, iy) {
            any = true;
            let z = region.node_point(i).z;
            if (z - p.z).abs() <= 2.0 {
                floor = true;
                let place = region.place(i);
                if (z - p.z).abs() <= 0.3 {
                    clear |= place.clear;
                    by_static |= place.blocked_by_static;
                } else {
                    unsure = true;
                }
            }
        }
        if floor {
            wall_run = 0;
            if !clear {
                if by_static {
                    object = true;
                } else {
                    unsure = true;
                }
            }
        } else if any {
            // Floor far above or below: a pit or a balcony, not a wall.
            unsure = true;
            wall_run = 0;
        } else {
            wall_run += 1;
            longest_wall = longest_wall.max(wall_run);
        }
    }
    if longest_wall >= 3 {
        Along::Wall
    } else if longest_wall > 0 || unsure {
        Along::Unsure
    } else if object {
        Along::Object
    } else {
        Along::Clear
    }
}

/// A place raised to the eye.
pub fn eye(p: &Position) -> Position {
    let mut q = *p;
    q.frame.origin.z += EYE;
    q
}

/// The line of sight between two places of `d`, each raised to the eye.
pub fn sight(d: &mut Dungeon, a: &Position, b: &Position) -> Option<bool> {
    let handle = d
        .world
        .create(ObjectId(0x5000_0002), Arc::clone(&d.player), true);
    let s = Sight::new(&mut d.world, handle);
    s.clear(&eye(a), &eye(b))
}

/// Build the rooms of `d` from its first cell, a slice of `slice` units at a time; the graph and
/// the slices it took.
pub fn rooms(d: &mut Dungeon, slice: u64) -> (RoomGraph, u32) {
    let first = d.first_cell();
    let region = d.nav.region(first).expect("the first cell is loaded");
    let start = start_of(region);
    let mut build = RoomBuild::new(region, &start).expect("a dungeon has rooms");
    let mut slices = 0;
    loop {
        slices += 1;
        let mut budget = slice;
        if let Some(g) = build.advance(region, &mut budget) {
            return (g, slices);
        }
        assert!(slices < 1_000_000, "the build ends");
    }
}

/// Where the patrol starts: a place of the largest walkable set.
pub fn start_of(region: &Region) -> Position {
    let (label, biggest) = largest_component(region);
    let i = region
        .places()
        .find(|i| label.get(i) == Some(&biggest))
        .expect("the set has a member");
    region.position(i)
}

/// Pairs of places on one floor whose straight line the grid reads as `want`, up to `n`, taken
/// in a fixed order over the region's clear places.
pub fn pairs(region: &Region, want: Along, n: usize, reach: (f32, f32)) -> Vec<(u32, u32)> {
    let clear: Vec<u32> = region.places().filter(|&i| region.is_clear(i)).collect();
    let mut out = Vec::new();
    let stride = (clear.len() / 97).max(1);
    'outer: for (k, &a) in clear.iter().enumerate().step_by(stride) {
        for &b in clear.iter().skip(k * 31 % clear.len()).step_by(stride * 7) {
            let (pa, pb) = (region.node_point(a), region.node_point(b));
            let d = ((pb.x - pa.x).powi(2) + (pb.y - pa.y).powi(2)).sqrt();
            if d < reach.0 || d > reach.1 || (pa.z - pb.z).abs() > 0.3 {
                continue;
            }
            if along(region, a, b) == want {
                out.push((a, b));
                if out.len() >= n {
                    break 'outer;
                }
            }
        }
    }
    out
}

/// Counts of the sweep's answers for pairs the grid reads one way: clear, blocked, unknown.
pub fn tally(d: &mut Dungeon, ps: &[(u32, u32)]) -> (usize, usize, usize) {
    let first = d.first_cell();
    let ends: Vec<(Position, Position)> = {
        let region = d.nav.region(first).expect("built");
        ps.iter()
            .map(|&(a, b)| (region.position(a), region.position(b)))
            .collect()
    };
    let mut out = (0, 0, 0);
    for (a, b) in &ends {
        match sight(d, a, b) {
            Some(true) => out.0 += 1,
            Some(false) => out.1 += 1,
            None => out.2 += 1,
        }
    }
    out
}

/// The dungeons the tests read, each in every era: Glenden Wood Dungeon, a six-cell one, rooms
/// of pillars and furniture, and one of many levels.
pub const DUNGEONS: [u16; 4] = [0x01E3, 0x010D, 0x0106, 0x01EE];

#[test]
#[ignore = "instrument: prints each era's rooms and how the sweep agrees with the grid"]
fn measure_rooms_and_lines_of_sight_in_each_era() {
    for era in Era::ALL {
        for block in DUNGEONS {
            let mut d = dungeon_of(era, block);
            if d.nav.region(d.first_cell()).is_err() {
                println!("{} {block:04X}: no first cell", era.name());
                continue;
            }
            let t = std::time::Instant::now();
            let (g, slices) = rooms(&mut d, 1024);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let region = d.nav.region(d.first_cell()).expect("built");
            let cells = region.cells().count();
            let places = region.place_count();
            let walls = pairs(region, Along::Wall, 40, (3.0, 25.0));
            let clears = pairs(region, Along::Clear, 40, (3.0, 25.0));
            let objects = pairs(region, Along::Object, 40, (2.0, 25.0));
            let reach = g.hops(g.start);
            println!(
                "{} {block:04X}: {cells} cells, {places} places, {} rooms in {slices} slices \
                 ({ms:.1} ms), unreached {}; walls {:?}, clear {:?}, objects {:?}",
                era.name(),
                g.len(),
                reach.iter().filter(|&&h| h == u32::MAX).count(),
                tally(&mut d, &walls),
                tally(&mut d, &clears),
                tally(&mut d, &objects),
            );
        }
    }
}

/// Whether a body at `a` walks to `b` within `steps` steps of the grid.
pub fn walks_within(region: &Region, a: u32, b: u32, steps: u32) -> bool {
    let mut seen = std::collections::BTreeSet::from([a]);
    let mut frontier = vec![a];
    for _ in 0..steps {
        let mut next = Vec::new();
        for i in frontier {
            if i == b {
                return true;
            }
            for j in region.neighbours(i) {
                if seen.insert(j) {
                    next.push(j);
                }
            }
        }
        if next.is_empty() {
            return false;
        }
        frontier = next;
    }
    seen.contains(&b)
}

/// Short lines through a wall: from a clear place 1.5 to 4 metres east, west, north or south to
/// a clear place on the same floor, the line crossing at least half a metre with no floor at any
/// height, the two places in different cells and a body walking at least three times the line's
/// length to get from one to the other.
pub fn walls(region: &Region, n: usize) -> Vec<(u32, u32)> {
    let clear: Vec<u32> = region.places().filter(|&i| region.is_clear(i)).collect();
    let stride = (clear.len() / 4000).max(1);
    let mut out = Vec::new();
    for &a in clear.iter().step_by(stride) {
        let pa = region.place(a);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for reach in [6, 10, 16] {
                let Some(b) = region
                    .column(pa.ix + dx * reach, pa.iy + dy * reach)
                    .find(|&j| region.is_clear(j) && (region.place(j).z - pa.z).abs() <= 0.3)
                else {
                    continue;
                };
                if region.place(b).cell == pa.cell || along(region, a, b) != Along::Wall {
                    continue;
                }
                let steps = u32::try_from(reach * 3).unwrap_or(0);
                if !walks_within(region, a, b, steps) {
                    out.push((a, b));
                    break;
                }
            }
            if out.len() >= n {
                return out;
            }
        }
    }
    out
}

/// Lines over floor the whole way between places in two different cells: through a doorway.
pub fn doorways(region: &Region, n: usize) -> Vec<(u32, u32)> {
    pairs(region, Along::Clear, 400, (3.0, 25.0))
        .into_iter()
        .filter(|&(a, b)| region.place(a).cell != region.place(b).cell)
        .take(n)
        .collect()
}

/// The footprints of static objects: connected places only a static keeps a body from, as
/// their size in places, middle (region space) and cell, largest first.
pub fn footprints(region: &Region) -> Vec<(usize, Vec3, CellId)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for i in region.places() {
        let p = region.place(i);
        if !p.blocked_by_static || seen.contains(&i) {
            continue;
        }
        let mut stack = vec![i];
        seen.insert(i);
        let mut members = Vec::new();
        while let Some(j) = stack.pop() {
            members.push(j);
            let pj = region.place(j);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                for k in region.column(pj.ix + dx, pj.iy + dy) {
                    let pk = region.place(k);
                    if pk.blocked_by_static && (pk.z - pj.z).abs() < 0.3 && seen.insert(k) {
                        stack.push(k);
                    }
                }
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let n = members.len() as f32;
        let c = members.iter().fold(Vec3::ZERO, |a, &j| {
            let q = region.node_point(j);
            Vec3::new(a.x + q.x / n, a.y + q.y / n, a.z + q.z / n)
        });
        out.push((members.len(), c, region.place(members[0]).cell));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    out
}

/// The places `dx`, `dy` either side of region point `c` in `cell`, as positions.
pub fn across(
    region: &Region,
    c: Vec3,
    cell: CellId,
    dx: f32,
    dy: f32,
) -> Option<(Position, Position)> {
    let a = region.nearest_place(
        &region_pos(region, cell, Vec3::new(c.x - dx, c.y - dy, c.z)),
        0.6,
    )?;
    let b = region.nearest_place(
        &region_pos(region, cell, Vec3::new(c.x + dx, c.y + dy, c.z)),
        0.6,
    )?;
    Some((region.position(a), region.position(b)))
}

#[test]
#[ignore = "instrument: walls, doorways and the static objects that block both ways, per era"]
fn explore_walls_and_objects() {
    for era in Era::ALL {
        for block in DUNGEONS {
            let mut d = dungeon_of(era, block);
            let first = d.first_cell();
            if d.nav.region(first).is_err() {
                continue;
            }
            let (w, dw, blobs) = {
                let region = d.nav.region(first).expect("built");
                (walls(region, 40), doorways(region, 40), footprints(region))
            };
            println!(
                "{} {block:04X}: walls {:?} of {}, doorways {:?} of {}",
                era.name(),
                tally(&mut d, &w),
                w.len(),
                tally(&mut d, &dw),
                dw.len()
            );
            let statics: Vec<(CellId, u32, Vec3)> = {
                let store = store_of(era);
                let mut loader = pyreal_world_data::env_cells::EnvCellLoader::new();
                loader
                    .load_block(&store, block)
                    .iter()
                    .flat_map(pyreal_world_data::env_cells::cell_statics)
                    .map(|s| (s.cell, s.id.0, s.frame.origin))
                    .collect()
            };
            let mut shown = 0;
            for (n, c, cell) in blobs.iter().filter(|b| b.0 <= 120) {
                let (ew, ns, side) = {
                    let region = d.nav.region(first).expect("built");
                    (
                        across(region, *c, *cell, 2.5, 0.0),
                        across(region, *c, *cell, 0.0, 2.5),
                        across(region, Vec3::new(c.x, c.y + 2.5, c.z), *cell, 2.5, 0.0),
                    )
                };
                let s1 = ew.and_then(|(a, b)| sight(&mut d, &a, &b));
                let s2 = ns.and_then(|(a, b)| sight(&mut d, &a, &b));
                let s3 = side.and_then(|(a, b)| sight(&mut d, &a, &b));
                if s1 == Some(false) && s2 == Some(false) {
                    let region = d.nav.region(first).expect("built");
                    let near = statics
                        .iter()
                        .map(|(sc, id, o)| {
                            let p = region
                                .to_region(&Position::new(*sc, Frame::new(*o, Quat::IDENTITY)));
                            (
                                ((p.x - c.x).powi(2) + (p.y - c.y).powi(2)).sqrt(),
                                *sc,
                                *id,
                                *o,
                            )
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    println!("  pillar? {n} places at {c:?} in {cell:?}, beside {s3:?}; nearest static {near:x?}");
                    shown += 1;
                    if shown >= 4 {
                        break;
                    }
                }
            }
        }
    }
}

/// A point of region space in `cell` as a position.
fn region_pos(region: &Region, cell: CellId, p: Vec3) -> Position {
    let off = region.to_region(&Position::new(cell, pyreal_primitives::Frame::default()));
    Position::new(
        cell,
        pyreal_primitives::Frame::new(
            Vec3::new(p.x - off.x, p.y - off.y, p.z),
            pyreal_primitives::Quat::IDENTITY,
        ),
    )
}

/// The dungeons of `era` the tests read: Glenden Wood Dungeon and the many-level one in every
/// era; the six-cell one and the rooms of pillars only from 2005 on.
pub fn dungeons_of(era: Era) -> &'static [u16] {
    match era {
        Era::Launch1999 => &[0x01E3, 0x01EE],
        _ => &DUNGEONS,
    }
}

#[test]
fn walls_between_cells_block_a_line_of_sight_in_each_era() {
    for era in Era::ALL {
        for block in [0x01E3, 0x01EE, 0x0106] {
            if era == Era::Launch1999 && block == 0x0106 {
                continue;
            }
            let mut d = dungeon_of(era, block);
            let w = walls(d.nav.region(d.first_cell()).expect("built"), 40);
            assert!(
                w.len() >= 8,
                "{} {block:04X}: {} walls found",
                era.name(),
                w.len()
            );
            let (clear, blocked, unknown) = tally(&mut d, &w);
            assert_eq!(
                (clear, unknown),
                (0, 0),
                "{} {block:04X}: {clear} of {} lines through a wall were clear, {unknown} unknown",
                era.name(),
                w.len()
            );
            assert_eq!(blocked, w.len());
        }
    }
}

#[test]
fn a_line_over_floor_through_a_doorway_is_clear_in_each_era() {
    for era in Era::ALL {
        let mut seen = 0;
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let w = doorways(d.nav.region(d.first_cell()).expect("built"), 40);
            let (clear, blocked, unknown) = tally(&mut d, &w);
            assert_eq!(
                (blocked, unknown),
                (0, 0),
                "{} {block:04X}: {blocked} of {} lines through a doorway were blocked",
                era.name(),
                w.len()
            );
            seen += clear;
        }
        assert!(seen >= 7, "{}: {seen} doorways looked through", era.name());
    }
}

/// The pillar of the many-level dungeon: setup `0x0200028F`, standing in cell `0x01EE02E9` on
/// the floor at -42 m, its footprint's middle at (60.04, -169.58).
pub const PILLAR_CELL: CellId = CellId(0x01EE_02E9);
pub const PILLAR: Vec3 = Vec3::new(60.04, -169.58, -42.0);

#[test]
fn the_pillar_blocks_a_line_of_sight_both_ways_and_one_beside_it_is_clear_in_each_era() {
    for era in Era::ALL {
        let statics: Vec<(CellId, u32)> = {
            let mut loader = pyreal_world_data::env_cells::EnvCellLoader::new();
            loader
                .load_block(&store_of(era), 0x01EE)
                .iter()
                .flat_map(pyreal_world_data::env_cells::cell_statics)
                .map(|s| (s.cell, s.id.0))
                .collect()
        };
        assert!(
            statics.contains(&(PILLAR_CELL, 0x0200_028F)),
            "{}: the pillar stands in its cell",
            era.name()
        );
        let mut d = dungeon_of(era, 0x01EE);
        let (ew, ns, beside, past) = {
            let r = d.nav.region(d.first_cell()).expect("built");
            let up = Vec3::new(PILLAR.x, PILLAR.y + 2.5, PILLAR.z);
            (
                across(r, PILLAR, PILLAR_CELL, 2.5, 0.0).expect("places east and west"),
                across(r, PILLAR, PILLAR_CELL, 0.0, 2.5).expect("places north and south"),
                across(r, up, PILLAR_CELL, 2.5, 0.0).expect("places beside it"),
                across(r, PILLAR, PILLAR_CELL, 2.5, 2.5).expect("places across a corner"),
            )
        };
        assert_eq!(
            sight(&mut d, &ew.0, &ew.1),
            Some(false),
            "{}: east to west",
            era.name()
        );
        assert_eq!(
            sight(&mut d, &ns.0, &ns.1),
            Some(false),
            "{}: south to north",
            era.name()
        );
        assert_eq!(
            sight(&mut d, &past.0, &past.1),
            Some(false),
            "{}: corner to corner",
            era.name()
        );
        assert_eq!(
            sight(&mut d, &beside.0, &beside.1),
            Some(true),
            "{}: beside it",
            era.name()
        );
        // Either way along a line gives the same answer.
        assert_eq!(
            sight(&mut d, &ew.1, &ew.0),
            Some(false),
            "{}: west to east",
            era.name()
        );
        assert_eq!(
            sight(&mut d, &beside.1, &beside.0),
            Some(true),
            "{}: beside it, back",
            era.name()
        );
    }
}

#[test]
fn each_eras_dungeons_split_into_rooms_every_one_reached_from_the_start() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let (g, _) = rooms(&mut d, 1024);
            let region = d.nav.region(d.first_cell()).expect("built");
            let name = format!("{} {block:04X}", era.name());
            assert!(!g.is_empty(), "{name}: no rooms");
            // Every room is reached from the start, and joins go both ways.
            assert!(
                g.hops(g.start).iter().all(|&h| h != u32::MAX),
                "{name}: a room no walk reaches"
            );
            for (i, r) in g.rooms.iter().enumerate() {
                let i = u32::try_from(i).expect("small");
                for &j in &r.neighbours {
                    assert!(
                        g.rooms[j as usize].neighbours.contains(&i),
                        "{name}: {i} joins {j} one way"
                    );
                }
                // Its middle is a place to stand, in one of its cells, and the room is found there.
                let at = region
                    .nearest_place(&r.centre, 0.1)
                    .expect("the middle is a place");
                assert!(
                    region.is_clear(at),
                    "{name}: room {i}'s middle is not clear"
                );
                assert!(
                    r.cells.binary_search(&r.centre.cell).is_ok(),
                    "{name}: room {i}'s middle"
                );
                // A room keeps to about one floor: its own reach up and down, and a step more
                // for a small room on a stair folded into it.
                assert!(
                    r.rise <= 3.0 * pyreal_navigation::ROOM_RISE,
                    "{name}: room {i} rises {} m",
                    r.rise
                );
                assert_eq!(
                    g.room_at(&r.centre),
                    Some(i),
                    "{name}: room {i} found at its middle"
                );
                assert!(
                    r.area >= pyreal_navigation::ROOM_LEAST
                        || g.len() == 1
                        || r.neighbours.is_empty()
                );
            }
            // Every cell of the largest walkable set is in a room.
            let (label, biggest) = largest_component(region);
            let walked: std::collections::BTreeSet<CellId> = label
                .iter()
                .filter(|(_, l)| **l == biggest)
                .map(|(i, _)| region.place(*i).cell)
                .collect();
            let roomed: std::collections::BTreeSet<CellId> = g
                .rooms
                .iter()
                .flat_map(|r| r.cells.iter().copied())
                .collect();
            let missing: Vec<_> = walked.difference(&roomed).collect();
            assert!(missing.is_empty(), "{name}: cells in no room: {missing:x?}");
            println!("{name}: {} rooms over {} cells", g.len(), walked.len());
        }
    }
}

#[test]
fn a_small_dungeon_is_one_room_and_a_big_one_many_in_each_era() {
    for era in [Era::EndOfRetail, Era::Feb2005] {
        let (g, _) = rooms(&mut dungeon_of(era, 0x010D), 1024);
        assert_eq!(g.len(), 1, "{}: the six-cell dungeon", era.name());
        assert!(g.rooms[0].neighbours.is_empty());
    }
    for era in Era::ALL {
        let (g, _) = rooms(&mut dungeon_of(era, 0x01E3), 1024);
        assert!(
            (150..=260).contains(&g.len()),
            "{}: Glenden Wood has {} rooms",
            era.name(),
            g.len()
        );
        let (g, _) = rooms(&mut dungeon_of(era, 0x01EE), 1024);
        assert!(
            (200..=350).contains(&g.len()),
            "{}: the many-level one has {} rooms",
            era.name(),
            g.len()
        );
    }
}

#[test]
fn the_rooms_are_the_same_built_in_small_slices_or_at_once() {
    let mut d = dungeon(0x0106);
    let (whole, one) = rooms(&mut d, u64::MAX);
    let (sliced, many) = rooms(&mut d, 37);
    assert_eq!(one, 1);
    assert!(many > 100, "{many} slices");
    assert_eq!(whole, sliced);
}

/// Times of `samples`, as mean, 99th percentile and slowest, in microseconds.
fn spread(mut samples: Vec<std::time::Duration>) -> (f64, f64, f64) {
    samples.sort();
    let n = samples.len().max(1);
    let mean = samples.iter().sum::<std::time::Duration>() / u32::try_from(n).unwrap_or(1);
    (
        mean.as_secs_f64() * 1e6,
        samples[n * 99 / 100].as_secs_f64() * 1e6,
        samples[n - 1].as_secs_f64() * 1e6,
    )
}

#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn timing_the_room_build_a_slice_at_a_time_and_a_line_of_sight() {
    for era in Era::ALL {
        for &block in dungeons_of(era) {
            let mut d = dungeon_of(era, block);
            let first = d.first_cell();
            let t = std::time::Instant::now();
            let _ = d.nav.region(first).expect("the first cell is loaded");
            let region_ms = t.elapsed().as_secs_f64() * 1000.0;
            // The planner's slice where it shares the frame's thread: 1024 units.
            let (slices, whole_ms, rooms) = {
                let region = d.nav.region(first).expect("built");
                let start = start_of(region);
                let mut build = RoomBuild::new(region, &start).expect("rooms");
                let mut slices = Vec::new();
                let clock = std::time::Instant::now();
                let g = loop {
                    let mut budget = 1024;
                    let t = std::time::Instant::now();
                    let done = build.advance(region, &mut budget);
                    slices.push(t.elapsed());
                    if let Some(g) = done {
                        break g;
                    }
                };
                (slices, clock.elapsed().as_secs_f64() * 1000.0, g.len())
            };
            let n = slices.len();
            let (mean, p99, slowest) = spread(slices);
            let lines: Vec<(Position, Position)> = {
                let region = d.nav.region(first).expect("built");
                walls(region, 40)
                    .into_iter()
                    .chain(doorways(region, 40))
                    .chain(pairs(region, Along::Unsure, 120, (2.0, 40.0)))
                    .map(|(a, b)| (region.position(a), region.position(b)))
                    .collect()
            };
            let handle = d
                .world
                .create(ObjectId(0x5000_0003), Arc::clone(&d.player), true);
            let sweep = Sight::new(&mut d.world, handle);
            let mut times = Vec::new();
            for _ in 0..5 {
                for (a, b) in &lines {
                    let t = std::time::Instant::now();
                    let _ = sweep.clear(&eye(a), &eye(b));
                    times.push(t.elapsed());
                }
            }
            let m = times.len();
            let (smean, sp99, sslow) = spread(times);
            println!(
                "{} {block:04X}: region {region_ms:.1} ms; {rooms} rooms in {n} slices of 1024 units, \
                 {whole_ms:.1} ms in all, a slice mean {mean:.0} us, p99 {p99:.0} us, slowest \
                 {slowest:.0} us; {m} lines of sight, mean {smean:.1} us, p99 {sp99:.1} us, slowest {sslow:.1} us",
                era.name()
            );
        }
    }
}

/// The rooms of each dungeon as a picture for a person to look at, into `PYREAL_ROOM_PICTURES`:
/// the floor two metres a square coloured by its room, each room's middle and the joins between
/// rooms, seen from above.
#[test]
#[ignore = "an instrument: draws each dungeon's rooms when PYREAL_ROOM_PICTURES is set"]
fn draw_the_rooms_of_each_dungeon() {
    let Some(dir) = std::env::var_os("PYREAL_ROOM_PICTURES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (era, block) in [
        (Era::EndOfRetail, 0x01E3_u16),
        (Era::EndOfRetail, 0x0106),
        (Era::Launch1999, 0x01E3),
    ] {
        let mut d = dungeon_of(era, block);
        let (g, _) = rooms(&mut d, 1024);
        let region = d.nav.region(d.first_cell()).expect("built");
        let mut squares: Vec<(f32, f32, usize)> = Vec::new();
        for i in region.places() {
            let p = region.place(i);
            if !p.clear || p.ix % 8 != 0 || p.iy % 8 != 0 {
                continue;
            }
            if let Some(r) = g.room_at(&region.position(i)) {
                let q = region.node_point(i);
                squares.push((q.x, q.y, r as usize));
            }
        }
        let xs = squares.iter().map(|s| s.0);
        let ys = squares.iter().map(|s| s.1);
        let (x0, x1) = (
            xs.clone().fold(f32::MAX, f32::min),
            xs.fold(f32::MIN, f32::max),
        );
        let (y0, y1) = (
            ys.clone().fold(f32::MAX, f32::min),
            ys.fold(f32::MIN, f32::max),
        );
        let scale = 4.0;
        let (w, h) = ((x1 - x0 + 8.0) * scale, (y1 - y0 + 8.0) * scale);
        let px = |x: f32| (x - x0 + 4.0) * scale;
        let py = |y: f32| (y1 - y + 4.0) * scale;
        let colour = |r: usize| {
            let hue = (r * 137) % 360;
            format!("hsl({hue},60%,55%)")
        };
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" style=\"background:#111\">\n"
        );
        for (x, y, r) in &squares {
            svg.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\"/>\n",
                px(*x) - scale,
                py(*y) - scale,
                scale * 2.0,
                scale * 2.0,
                colour(*r)
            ));
        }
        let centre = |r: &pyreal_navigation::Room| region.to_region(&r.centre);
        for (i, r) in g.rooms.iter().enumerate() {
            let a = centre(r);
            for &j in r.neighbours.iter().filter(|&&j| j as usize > i) {
                let b = centre(&g.rooms[j as usize]);
                svg.push_str(&format!(
                    "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#fff\" stroke-width=\"1\" opacity=\"0.6\"/>\n",
                    px(a.x), py(a.y), px(b.x), py(b.y)
                ));
            }
        }
        for (i, r) in g.rooms.iter().enumerate() {
            let a = centre(r);
            let fill = if i == g.start as usize {
                "#ff0"
            } else {
                "#fff"
            };
            svg.push_str(&format!(
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3\" fill=\"{fill}\"/>\n",
                px(a.x),
                py(a.y)
            ));
        }
        svg.push_str("</svg>\n");
        let name = format!(
            "rooms-{}-{block:04X}.svg",
            era.name().replace(' ', "-").to_lowercase()
        );
        std::fs::write(dir.join(&name), svg).expect("the picture is written");
        println!("{name}: {} rooms, {} squares", g.len(), squares.len());
    }
}

#[test]
#[ignore = "instrument: Grievous Vault's region, its walkable parts and the rooms from its portal's end"]
fn explore_grievous_vault() {
    for era in [Era::Launch1999, Era::Feb2005, Era::EndOfRetail] {
        let mut d = dungeon_of(era, 0x0189);
        let entry = CellId(0x0189_0321);
        let links: std::collections::HashMap<u32, Vec<u32>> = (0x0100..0x0400_u32)
            .filter_map(|i| {
                let c = CellId(0x0189_0000 | i);
                pyreal_navigation::NavSource::env_cell(d.nav.source(), c)
                    .map(|g| (c.0, g.portals.iter().map(|p| p.other_cell_id).collect()))
            })
            .collect();
        for i in [0x0310_u32, 0x0312, 0x0324, 0x0325, 0x0311, 0x0313] {
            let c = CellId(0x0189_0000 | i);
            if let Some(g) = pyreal_navigation::NavSource::env_cell(d.nav.source(), c) {
                let ups: Vec<(f32, f32, f32)> = g
                    .physics_polygons
                    .iter()
                    .filter(|p| p.plane.normal.z > 0.1)
                    .map(|p| {
                        let zs = p.vertices.iter().map(|v| v.z);
                        (
                            (p.plane.normal.z * 100.0).round() / 100.0,
                            zs.clone().fold(f32::MAX, f32::min),
                            zs.fold(f32::MIN, f32::max),
                        )
                    })
                    .collect();
                println!(
                    "  {i:04X}: {} polygons, frame {:?}, up-facing (nz, z0, z1): {ups:?}",
                    g.physics_polygons.len(),
                    g.frame.origin
                );
            }
        }
        let Ok(region) = d.nav.region(entry) else {
            println!("{}: no region", era.name());
            continue;
        };
        let (label, sizes) = region.components();
        let mut big: Vec<(usize, usize)> = sizes.iter().enumerate().map(|(i, s)| (i, *s)).collect();
        big.sort_by_key(|x| std::cmp::Reverse(x.1));
        let near = region
            .places()
            .find(|&i| region.place(i).cell == entry && region.is_clear(i));
        let start_label = near.and_then(|i| label.get(&i).copied());
        println!(
            "{}: {} cells, {} places, {} parts, biggest {:?}, entry's part {start_label:?} of size {:?}",
            era.name(),
            region.cells().count(),
            region.place_count(),
            sizes.len(),
            &big[..big.len().min(6)],
            start_label.and_then(|l| sizes.get(l as usize))
        );
        // Cells per part.
        for &(part, n) in big.iter().take(6) {
            let cells: std::collections::BTreeSet<u32> = region
                .places()
                .filter(|i| label.get(i) == Some(&u32::try_from(part).unwrap_or(0)))
                .map(|i| region.place(i).cell.0 & 0xFFFF)
                .collect();
            println!(
                "  part {part} ({n} places): {} cells, e.g. {:04X?}",
                cells.len(),
                cells.iter().take(8).collect::<Vec<_>>()
            );
        }
        if let Some(l) = start_label {
            let cells_of = |part: u32| -> std::collections::BTreeMap<u32, (f32, f32)> {
                let mut m: std::collections::BTreeMap<u32, (f32, f32)> = Default::default();
                for i in region.places().filter(|i| label.get(i) == Some(&part)) {
                    let p = region.place(i);
                    let e = m.entry(p.cell.0).or_insert((f32::MAX, f32::MIN));
                    e.0 = e.0.min(p.z);
                    e.1 = e.1.max(p.z);
                }
                m
            };
            let mine = cells_of(l);
            println!(
                "  entry part cells: {:04X?}",
                mine.iter()
                    .map(|(c, z)| (c & 0xFFFF, z))
                    .collect::<Vec<_>>()
            );
            for c in mine.keys() {
                for &o in links.get(c).into_iter().flatten() {
                    if o == u32::MAX || mine.contains_key(&o) {
                        continue;
                    }
                    let theirs: Vec<(u32, f32, f32)> = region
                        .places()
                        .filter(|&i| region.place(i).cell.0 == o)
                        .filter_map(|i| label.get(&i).map(|lab| (*lab, region.place(i).z)))
                        .fold(
                            std::collections::BTreeMap::<u32, (f32, f32)>::new(),
                            |mut m, (lab, z)| {
                                let e = m.entry(lab).or_insert((f32::MAX, f32::MIN));
                                e.0 = e.0.min(z);
                                e.1 = e.1.max(z);
                                m
                            },
                        )
                        .into_iter()
                        .map(|(lab, (a, b))| (lab, a, b))
                        .collect();
                    let clear = region
                        .places()
                        .filter(|&i| region.place(i).cell.0 == o)
                        .filter(|&i| region.is_clear(i))
                        .count();
                    let all = region
                        .places()
                        .filter(|&i| region.place(i).cell.0 == o)
                        .count();
                    println!(
                        "    {:04X} -> {:04X}: {clear} of {all} places clear, parts {theirs:?}",
                        c & 0xFFFF,
                        o & 0xFFFF
                    );
                }
            }
        }
        if let Some(i) = near {
            let start = region.position(i);
            println!(
                "  entry place {:08X} {:?}",
                start.cell.0, start.frame.origin
            );
            let mut build = RoomBuild::new(region, &start).expect("rooms");
            let g = loop {
                let mut budget = u64::MAX;
                if let Some(g) = build.advance(region, &mut budget) {
                    break g;
                }
            };
            println!("  rooms from the entry: {}", g.len());
        }
    }
}

/// Grievous Vault's portal sets a body down on a landing 6 m above the rest of the dungeon, joined
/// to it only by the drop off its edge (the cells beside it have no floor): the rooms from there
/// go on down the drop.
#[test]
fn grievous_vaults_rooms_from_its_portals_end_go_on_down_the_drop_in_each_era() {
    for era in [Era::Launch1999, Era::Feb2005, Era::EndOfRetail] {
        let mut d = dungeon_of(era, 0x0189);
        let entry = CellId(0x0189_0321);
        let start = {
            let region = d.nav.region(entry).expect("the vault's region");
            let i = region
                .places()
                .find(|&i| region.place(i).cell == entry && region.is_clear(i))
                .expect("a floor at the portal's end");
            region.position(i)
        };
        let mut build = d.nav.room_build(&start).expect("rooms");
        let g = loop {
            let mut budget = u64::MAX;
            let region = d.nav.region(entry).expect("built");
            if let Some(g) = build.advance(region, &mut budget) {
                break g;
            }
        };
        println!("{}: {} rooms from the portal's end", era.name(), g.len());
        assert!(
            g.len() >= 100,
            "{}: {} rooms from the portal's end",
            era.name(),
            g.len()
        );
        let landing = g.room_at(&start).expect("the landing is a room");
        let below = g.hops(landing);
        assert!(
            below.iter().filter(|&&h| h != u32::MAX).count() >= 100,
            "{}: the rooms below are reached from the landing",
            era.name()
        );
    }
}

#[test]
fn an_arrow_rising_down_a_dungeon_meets_ceilings_its_straight_line_passes_under() {
    let mut d = dungeon(0x0106);
    let first = d.first_cell();
    let ends: Vec<(Position, Position)> = {
        let region = d.nav.region(first).expect("built");
        pairs(region, Along::Clear, 200, (14.0, 60.0))
            .into_iter()
            .map(|(a, b)| (region.position(a), region.position(b)))
            .collect()
    };
    let handle = d
        .world
        .create(ObjectId(0x5000_0004), Arc::clone(&d.player), true);
    let s = Sight::new(&mut d.world, handle);
    let (mut straight, mut fast, mut bow) = (0, 0, 0);
    for (a, b) in &ends {
        let (a, b) = (eye(a), eye(b));
        if s.clear(&a, &b) != Some(true) {
            continue;
        }
        straight += 1;
        let flies = |speed| {
            s.flies(
                &a,
                &b,
                Flight::Missile {
                    speed,
                    room: pyreal_client_runtime::flight::CLEARANCE,
                },
            ) == Some(true)
        };
        fast += usize::from(flies(400.0));
        bow += usize::from(flies(pyreal_client_runtime::flight::BOW_SPEED));
    }
    println!("{straight} clear lines, flown fast {fast}, by a bow {bow}");
    assert!(straight >= 2, "{straight} long lines");
    // So fast it hardly rises, it flies where the line is clear; at a bow's speed not every
    // such line is flown.
    assert_eq!(fast, straight);
    assert!(bow < straight, "nothing met a ceiling");
}
