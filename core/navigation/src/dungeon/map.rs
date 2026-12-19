//! A dungeon landblock's map as RynthAi's dungeon patrol reads it, ported from `GetGeometry` in
//! `DungeonPathfinder.Rooms.cs`, the map polygons of `Raycasting/DungeonLOS.cs` and the placed
//! collision of `Raycasting/GeometryLoader.cs`. The cells give the graph, their drawn polygons the
//! portals and walls, and their collision polygons the floors, all placed in the landblock by each
//! cell's frame. The objects the cells place become triangles, their parts' collision polygons or
//! else each cylinder and sphere as a closed solid of its own, and join the map. Then the doorways
//! a placed object stands across and the ledges over 1.5 m are closed in the graph. RynthAi works
//! these out in world units; here they are in the landblock's own space, which keeps a few more
//! digits in single precision and changes nothing else.

use std::collections::HashMap;
use std::sync::Arc;

use pyreal_physics::source::SetupGeometry;
use pyreal_physics::DungeonCell;
use pyreal_primitives::frame::localtoglobal;
use pyreal_primitives::num::math::{cos, sin};
use pyreal_primitives::{DataId, Frame, LandblockId, Vec3};

use super::blocked::{add_placed_objects_to, close_map_blocks_of};
use super::floor_map::FloorInput;
use super::geometry::DungeonGeometry;
use super::graph::{build_graph, Graph};
use crate::source::NavSource;

/// A setup's collision is capped at this many triangles (`MAX_STATIC_TRIANGLES`).
pub const MAX_STATIC_TRIANGLES: usize = 200_000;
/// The body band a landblock object must reach into over a cell's floor to be filed under it
/// (`BodyBandLow`) ...
const BODY_BAND_LOW: f32 = 0.45;
/// ... and its top (`BodyBandHigh`).
const BODY_BAND_HIGH: f32 = 1.83;
/// A cylinder or a large sphere is this many sides round (`SolidSlices`).
pub const SOLID_SLICES: usize = 12;
/// A large sphere has this many stacks (`SphereStacks`).
pub const SPHERE_STACKS: usize = 8;
/// A small sphere is this many sides round (`SmallSphereSlices`) ...
pub const SMALL_SPHERE_SLICES: usize = 8;
/// ... with this many stacks (`SmallSphereStacks`) ...
pub const SMALL_SPHERE_STACKS: usize = 4;
/// ... when its radius is under this (`SmallSphereRadius`).
pub const SMALL_SPHERE_RADIUS: f32 = 0.25;
/// A floor polygon's normal points up or down at least this much (`|nz| / len >= 0.4`).
const MAP_FLOOR_NZ: f32 = 0.4;

/// One placed piece of collision as triangles in the landblock, with its box: a model's polygons,
/// or one cylinder or sphere of it as a closed solid (a `BoundingVolume` of
/// `GetDungeonStaticMeshes`).
#[derive(Debug, Clone, PartialEq)]
pub struct StaticMesh {
    pub setup_id: u32,
    pub cell_id: u32,
    /// Three vertices a triangle.
    pub triangles: Vec<Vec3>,
    pub min: Vec3,
    pub max: Vec3,
    /// A cylinder's or a sphere's solid, not a model's own polygons (`Round`).
    pub round: bool,
}

/// A dungeon landblock's graph and geometry with what building them did, one line each for the
/// build log (`GetGeometry`, with RynthAi's `PlacedNote`, `BlockedNote` and `LedgeNote`).
#[derive(Debug)]
pub struct DungeonMap {
    /// The cell graph, its blocked doorways and ledges closed.
    pub graph: Graph,
    pub geometry: DungeonGeometry,
    pub placed_note: Option<String>,
    pub blocked_note: Option<String>,
    pub ledge_note: Option<String>,
}

/// The map of dungeon landblock `block` (`GetGeometry`): the graph of its cells, the openings,
/// floors and walls of their polygons, the objects they place on it, and the graph with the
/// doorways those objects stand across and the ledges closed. `None` when the source gives the
/// block no cells.
pub fn dungeon_map<S: NavSource + ?Sized>(source: &S, block: u16) -> Option<DungeonMap> {
    let cells = source.dungeon_cells(block);
    if cells.is_empty() {
        return None;
    }
    let mut graph = build_graph(block, &cells);
    // The openings from the dat, for the floor map: the graph has its ledges closed below.
    let openings: Vec<(u32, u32)> = graph
        .values()
        .flat_map(|n| n.neighbors.iter().map(move |&nb| (n.cell, nb)))
        .collect();
    let (portals, walls) = dungeon_map_polygons(&cells);
    let floors = dungeon_map_floor_polygons(&cells);
    let mut geometry = DungeonGeometry::build(&graph, &portals, &floors, &walls);
    let statics = dungeon_static_meshes(source, block, &cells, &floors);
    let placed_note = add_placed_objects_to(&mut geometry, &statics);
    let (blocked_note, ledge_note) = close_map_blocks_of(&mut graph, &geometry, &statics);
    // The floor map, from the collision polygons of the cells and of what they place, built when
    // first asked for (`BuildFloorMap`).
    geometry.set_floor_input(FloorInput {
        polys: dungeon_collision_polygons(&cells),
        objects: statics
            .iter()
            .filter(|s| s.triangles.len() >= 3)
            .map(|s| (s.cell_id, s.triangles.clone()))
            .collect(),
        openings,
    });
    geometry.set_whole_graph(&graph);
    Some(DungeonMap {
        graph,
        geometry,
        placed_note,
        blocked_note,
        ledge_note,
    })
}

/// Every drawn polygon of the cells placed in the landblock, split into the portals and the rest,
/// each with its cell (`LoadDungeonMapPolygons`).
#[must_use]
#[allow(clippy::type_complexity)]
pub fn dungeon_map_polygons(
    cells: &[DungeonCell],
) -> (Vec<(u32, Vec<Vec3>)>, Vec<(u32, Vec<Vec3>)>) {
    let mut portals = Vec::new();
    let mut walls = Vec::new();
    for c in cells {
        for p in &c.drawn {
            if p.vertices.len() < 3 {
                continue;
            }
            let v = placed(&c.frame, &p.vertices);
            if p.portal {
                portals.push((c.id.0, v));
            } else {
                walls.push((c.id.0, v));
            }
        }
    }
    (portals, walls)
}

/// The cells' near-level polygons placed in the landblock, each with its cell
/// (`LoadDungeonMapFloorPolygons`). They are the collision polygons, or the drawn ones for a cell
/// with none, portals left out, whose normal points up or down at 0.4 and more. Ceilings are in
/// it, and [`DungeonGeometry::build`] keeps only what faces up.
#[must_use]
pub fn dungeon_map_floor_polygons(cells: &[DungeonCell]) -> Vec<(u32, Vec<Vec3>)> {
    map_polygons(cells, true)
}

/// Every collision polygon of the cells placed in the landblock, whichever way it faces, each
/// with its cell, the drawn ones for a cell with none, portals left out
/// (`GetDungeonCollisionPolygons`): what the floor map is built from.
#[must_use]
pub fn dungeon_collision_polygons(cells: &[DungeonCell]) -> Vec<(u32, Vec<Vec3>)> {
    map_polygons(cells, false)
}

fn map_polygons(cells: &[DungeonCell], floors_only: bool) -> Vec<(u32, Vec<Vec3>)> {
    let mut out = Vec::new();
    for c in cells {
        let polys: Vec<(&[Vec3], bool)> = if c.physics.is_empty() {
            c.drawn
                .iter()
                .map(|p| (p.vertices.as_slice(), p.portal))
                .collect()
        } else {
            c.physics.iter().map(|p| (p.as_slice(), false)).collect()
        };
        for (verts, portal) in polys {
            // A portal is an opening, never floor. Only the drawn fallback has any.
            if verts.len() < 3 || portal {
                continue;
            }
            let w = placed(&c.frame, verts);
            let (mut nx, mut ny, mut nz) = (0.0_f32, 0.0_f32, 0.0_f32);
            let n = w.len();
            for i in 0..n {
                let (a, b) = (w[i], w[(i + 1) % n]);
                nx += (a.y - b.y) * (a.z + b.z);
                ny += (a.z - b.z) * (a.x + b.x);
                nz += (a.x - b.x) * (a.y + b.y);
            }
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            if len < 0.0001 || (floors_only && nz.abs() / len < MAP_FLOOR_NZ) {
                continue;
            }
            out.push((c.id.0, w));
        }
    }
    out
}

fn placed(frame: &Frame, v: &[Vec3]) -> Vec<Vec3> {
    v.iter().map(|&p| localtoglobal(frame, p)).collect()
}

/// What a setup collides with (`StaticCollisionKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CollisionKind {
    None,
    Polygons,
    Cylinders,
    Spheres,
}

/// A setup's collision in its own space (`SetupCollision`).
#[derive(Debug, Clone)]
struct SetupCollision {
    kind: CollisionKind,
    triangles: Vec<Vec3>,
    cylinders: Vec<(Vec3, f32, f32)>,
    spheres: Vec<(Vec3, f32)>,
}

/// A setup's collision, its parts' collision polygons as triangles posed and scaled as the game
/// places them, else its cylinders, else its spheres (`BuildSetupCollision`). A bare graphics
/// object (`0x01……`) is one part at the object's origin, size 1, and has no cylinders or spheres.
fn setup_collision(g: Option<&SetupGeometry>, id: u32) -> SetupCollision {
    let mut c = SetupCollision {
        kind: CollisionKind::None,
        triangles: Vec::new(),
        cylinders: Vec::new(),
        spheres: Vec::new(),
    };
    let Some(g) = g else {
        return c;
    };
    let kind = id & 0xFF00_0000;
    let bare = kind == 0x0100_0000;
    if !bare && kind != 0x0200_0000 {
        return c;
    }
    for part in &g.parts {
        let Some(bsp) = &part.physics_bsp else {
            continue;
        };
        let to_setup = |v: Vec3| -> Vec3 {
            if bare {
                return v;
            }
            let s = part.default_scale;
            localtoglobal(
                &part.placement_frame,
                Vec3::new(v.x * s.x, v.y * s.y, v.z * s.z),
            )
        };
        for poly in &bsp.polygons {
            let face = &poly.vertices;
            if c.triangles.len() / 3 >= MAX_STATIC_TRIANGLES || face.len() < 3 {
                continue;
            }
            let tv0 = to_setup(face[0]);
            for i in 1..face.len() - 1 {
                c.triangles.push(tv0);
                c.triangles.push(to_setup(face[i]));
                c.triangles.push(to_setup(face[i + 1]));
            }
        }
        if bare {
            break;
        }
    }
    if c.triangles.is_empty() && !bare {
        c.cylinders = g
            .cyl_spheres
            .iter()
            .map(|y| (y.low_pt, y.radius, y.height))
            .collect();
        c.spheres = g.spheres.iter().map(|s| (s.center, s.radius)).collect();
    }
    if c.triangles.len() >= 3 {
        c.kind = CollisionKind::Polygons;
        c.cylinders.clear();
        c.spheres.clear();
    } else if !c.cylinders.is_empty() {
        c.kind = CollisionKind::Cylinders;
        c.spheres.clear();
    } else if !c.spheres.is_empty() {
        c.kind = CollisionKind::Spheres;
    }
    c
}

/// A setup's collision placed by a frame in the landblock (`PlaceCollision`). Cylinders stay
/// upright, as the game moves only a cylinder's low point with the object. Each cylinder and
/// sphere is a closed piece of its own.
fn place_collision(setup_id: u32, cell_id: u32, c: &SetupCollision, f: &Frame) -> Vec<StaticMesh> {
    let w = |local: Vec3| localtoglobal(f, local);
    let mut parts = Vec::new();
    match c.kind {
        CollisionKind::Polygons => {
            let tris: Vec<Vec3> = c.triangles.iter().map(|&v| w(v)).collect();
            parts.push(mesh_of(setup_id, cell_id, tris, false));
        }
        CollisionKind::Cylinders => {
            for &(low, radius, height) in &c.cylinders {
                let mut list = Vec::with_capacity(SOLID_SLICES * 12);
                append_cylinder_solid(&mut list, w(low), radius, height);
                if !list.is_empty() {
                    parts.push(mesh_of(setup_id, cell_id, list, true));
                }
            }
        }
        CollisionKind::Spheres => {
            for &(centre, radius) in &c.spheres {
                let mut list = Vec::with_capacity(SOLID_SLICES * SPHERE_STACKS * 6);
                append_sphere_solid(&mut list, w(centre), radius);
                if !list.is_empty() {
                    parts.push(mesh_of(setup_id, cell_id, list, true));
                }
            }
        }
        CollisionKind::None => {}
    }
    if parts.is_empty() {
        parts.push(mesh_of(setup_id, cell_id, vec![w(Vec3::ZERO)], false));
    }
    parts
}

/// A triangle list as a mesh with its own box (`MeshOf`).
fn mesh_of(setup_id: u32, cell_id: u32, triangles: Vec<Vec3>, round: bool) -> StaticMesh {
    let mut min = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut max = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
    for v in &triangles {
        min = Vec3::new(min.x.min(v.x), min.y.min(v.y), min.z.min(v.z));
        max = Vec3::new(max.x.max(v.x), max.y.max(v.y), max.z.max(v.z));
    }
    StaticMesh {
        setup_id,
        cell_id,
        triangles,
        min,
        max,
        round,
    }
}

/// The placed collision of a dungeon landblock as `(setup, cell, mesh)`, triangle pieces only
/// (`GetDungeonStaticMeshes` over `BuildStaticCollision`): every cell's placed objects in cell
/// order, then the landblock's own objects that stand over a cell's floor at body height, filed
/// under that cell. Objects nothing collides with are left out. `floors` is
/// [`dungeon_map_floor_polygons`] of `cells`.
pub fn dungeon_static_meshes<S: NavSource + ?Sized>(
    source: &S,
    block: u16,
    cells: &[DungeonCell],
    floors: &[(u32, Vec<Vec3>)],
) -> Vec<StaticMesh> {
    // ORDER-OK: lookup only.
    let mut collisions: HashMap<u32, Arc<SetupCollision>> = HashMap::new();
    let mut collision = |id: DataId| -> Arc<SetupCollision> {
        Arc::clone(
            collisions
                .entry(id.0)
                .or_insert_with(|| Arc::new(setup_collision(source.setup(id).as_deref(), id.0))),
        )
    };
    let mut out = Vec::new();
    for c in cells {
        for (id, frame) in &c.static_objects {
            let col = collision(*id);
            if col.kind == CollisionKind::None {
                continue;
            }
            out.extend(place_collision(id.0, c.id.0, &col, frame));
        }
    }
    add_landblock_objects_on_floors(source, block, floors, &mut collision, &mut out);
    out
}

/// The landblock's own objects that collide and stand over a cell's floor with something in the
/// body band above it, each filed under the cell whose floor it overlaps most
/// (`AddLandblockObjectsOnFloors`). RynthAi reads them from the landblock's object list, which has
/// no scale; the source here may list generated scenery with them, so only objects at scale 1 are
/// taken.
fn add_landblock_objects_on_floors<S: NavSource + ?Sized>(
    source: &S,
    block: u16,
    floors: &[(u32, Vec<Vec3>)],
    collision: &mut dyn FnMut(DataId) -> Arc<SetupCollision>,
    into: &mut Vec<StaticMesh>,
) {
    let mut placed_objects: Vec<Vec<StaticMesh>> = Vec::new();
    for s in source.land_statics(LandblockId(block)) {
        #[allow(clippy::float_cmp)]
        if s.scale != 1.0 || s.frame.origin.x.is_nan() || s.frame.origin.x.abs() > 50_000.0 {
            continue;
        }
        let c = collision(s.id);
        if c.kind == CollisionKind::None {
            continue;
        }
        placed_objects.push(place_collision(s.id.0, 0, &c, &s.frame));
    }
    if placed_objects.is_empty() || floors.is_empty() {
        return;
    }
    let boxes: Vec<(f32, f32, f32, f32, f32, f32)> = floors
        .iter()
        .map(|(_, v)| {
            v.iter().fold(
                (f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN),
                |b, p| {
                    (
                        b.0.min(p.x),
                        b.1.min(p.y),
                        b.2.min(p.z),
                        b.3.max(p.x),
                        b.4.max(p.y),
                        b.5.max(p.z),
                    )
                },
            )
        })
        .collect();
    for mut parts in placed_objects {
        let mut m_min = parts[0].min;
        let mut m_max = parts[0].max;
        for p in &parts[1..] {
            m_min = Vec3::new(
                m_min.x.min(p.min.x),
                m_min.y.min(p.min.y),
                m_min.z.min(p.min.z),
            );
            m_max = Vec3::new(
                m_max.x.max(p.max.x),
                m_max.y.max(p.max.y),
                m_max.z.max(p.max.z),
            );
        }
        let mut best_cell = 0;
        let mut best_area = 0.01; // a sliver along a wall's foot doesn't count
        for (f, b) in boxes.iter().enumerate() {
            if b.3 < m_min.x || b.0 > m_max.x || b.4 < m_min.y || b.1 > m_max.y {
                continue;
            }
            // Something of it in the body band over this floor.
            if m_max.z <= b.2 + BODY_BAND_LOW || m_min.z >= b.5 + BODY_BAND_HIGH {
                continue;
            }
            let area = clipped_area(
                &floors[f].1,
                f64::from(m_min.x),
                f64::from(m_min.y),
                f64::from(m_max.x),
                f64::from(m_max.y),
            );
            if area > best_area {
                best_area = area;
                best_cell = floors[f].0;
            }
        }
        if best_cell == 0 {
            continue;
        }
        for p in &mut parts {
            p.cell_id = best_cell;
        }
        into.extend(parts);
    }
}

/// The area of a polygon, seen from above, inside the box `[x0, x1]` by `[y0, y1]`, clipped
/// against the box's four sides (`ClippedArea`).
#[must_use]
pub fn clipped_area(poly: &[Vec3], x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let mut pts: Vec<(f64, f64)> = poly
        .iter()
        .map(|p| (f64::from(p.x), f64::from(p.y)))
        .collect();
    let inside = |side: usize, q: (f64, f64)| match side {
        0 => q.0 >= x0,
        1 => q.0 <= x1,
        2 => q.1 >= y0,
        _ => q.1 <= y1,
    };
    let cross = |side: usize, a: (f64, f64), b: (f64, f64)| {
        let t = match side {
            0 => (x0 - a.0) / (b.0 - a.0),
            1 => (x1 - a.0) / (b.0 - a.0),
            2 => (y0 - a.1) / (b.1 - a.1),
            _ => (y1 - a.1) / (b.1 - a.1),
        };
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    let mut side = 0;
    while side < 4 && pts.len() >= 3 {
        let mut out = Vec::with_capacity(pts.len() + 4);
        for i in 0..pts.len() {
            let cur = pts[i];
            let prev = pts[(i + pts.len() - 1) % pts.len()];
            let (ci, pi) = (inside(side, cur), inside(side, prev));
            if ci {
                if !pi {
                    out.push(cross(side, prev, cur));
                }
                out.push(cur);
            } else if pi {
                out.push(cross(side, prev, cur));
            }
        }
        pts = out;
        side += 1;
    }
    if pts.len() < 3 {
        return 0.0;
    }
    let mut a2 = 0.0;
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        a2 += p.0 * q.1 - q.0 * p.1;
    }
    a2.abs() / 2.0
}

/// An n-gon's corner radius over the radius of the circle with its area (`AreaScale`).
#[must_use]
pub fn area_scale(n: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let n = n as f64;
    (std::f64::consts::PI / (n / 2.0 * sin(2.0 * std::f64::consts::PI / n))).sqrt()
}

/// How far out a sphere's rings go so its side's chords straddle the true surface
/// (`RingScale`).
#[must_use]
pub fn ring_scale(stacks: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let stacks = stacks as f64;
    2.0 / (1.0 + cos(std::f64::consts::PI / (2.0 * stacks)))
}

#[allow(clippy::cast_precision_loss)]
fn angle(k: usize, n: usize) -> f64 {
    2.0 * std::f64::consts::PI * k as f64 / n as f64
}

/// A closed upright prism round `(low, radius, height)`, its corners out by [`area_scale`] so a
/// level cut has the circle's area, as triangles appended to `into` (`AppendCylinderSolid`).
#[allow(clippy::cast_possible_truncation)] // f64 to f32 for the vertices, as RynthAi stores them
pub fn append_cylinder_solid(into: &mut Vec<Vec3>, low: Vec3, radius: f32, height: f32) {
    if radius.partial_cmp(&0.001) != Some(std::cmp::Ordering::Greater)
        || height.partial_cmp(&0.001) != Some(std::cmp::Ordering::Greater)
    {
        return;
    }
    let n = SOLID_SLICES;
    let r = f64::from(radius) * area_scale(n);
    let mut bot = Vec::with_capacity(n);
    let mut top = Vec::with_capacity(n);
    for k in 0..n {
        let a = angle(k, n);
        let x = (f64::from(low.x) + r * cos(a)) as f32;
        let y = (f64::from(low.y) + r * sin(a)) as f32;
        bot.push(Vec3::new(x, y, low.z));
        top.push(Vec3::new(x, y, low.z + height));
    }
    for k in 0..n {
        let k1 = (k + 1) % n;
        into.extend_from_slice(&[bot[k], bot[k1], top[k1], bot[k], top[k1], top[k]]);
    }
    for k in 1..n - 1 {
        into.extend_from_slice(&[bot[0], bot[k + 1], bot[k], top[0], top[k], top[k + 1]]);
    }
}

/// A closed solid round the sphere `(centre, radius)`, 12 slices by 8 stacks, or 8 by 4 under
/// 0.25 m, its rings pushed out so its side straddles the true surface, as triangles appended to
/// `into` (`AppendSphereSolid`).
#[allow(clippy::cast_possible_truncation)] // f64 to f32 for the vertices, as RynthAi stores them
pub fn append_sphere_solid(into: &mut Vec<Vec3>, centre: Vec3, radius: f32) {
    if radius.partial_cmp(&0.001) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    let small = radius < SMALL_SPHERE_RADIUS;
    let (n, stacks) = if small {
        (SMALL_SPHERE_SLICES, SMALL_SPHERE_STACKS)
    } else {
        (SOLID_SLICES, SPHERE_STACKS)
    };
    let rr = f64::from(radius) * ring_scale(stacks);
    let scale = area_scale(n);
    let mut rings: Vec<Vec<Vec3>> = Vec::with_capacity(stacks - 1);
    for j in 1..stacks {
        #[allow(clippy::cast_precision_loss)]
        let phi = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * j as f64 / stacks as f64;
        let rho = rr * cos(phi) * scale;
        let z = (f64::from(centre.z) + rr * sin(phi)) as f32;
        rings.push(
            (0..n)
                .map(|k| {
                    let a = angle(k, n);
                    Vec3::new(
                        (f64::from(centre.x) + rho * cos(a)) as f32,
                        (f64::from(centre.y) + rho * sin(a)) as f32,
                        z,
                    )
                })
                .collect(),
        );
    }
    let south = Vec3::new(centre.x, centre.y, (f64::from(centre.z) - rr) as f32);
    let north = Vec3::new(centre.x, centre.y, (f64::from(centre.z) + rr) as f32);
    let last = rings.len() - 1;
    for k in 0..n {
        let k1 = (k + 1) % n;
        into.extend_from_slice(&[south, rings[0][k1], rings[0][k]]);
        for j in 0..last {
            let (lo, hi) = (&rings[j], &rings[j + 1]);
            into.extend_from_slice(&[lo[k], lo[k1], hi[k1], lo[k], hi[k1], hi[k]]);
        }
        into.extend_from_slice(&[north, rings[last][k], rings[last][k1]]);
    }
}
