//! The interior cells of a landblock, wired onto both of their consumers.
//!
//! **This module wires; it does not implement.** Everything here is a conversion between shapes
//! other crates already own:
//!
//! | Decision | Whose |
//! |---|---|
//! | decoding environment-cell and environment records | [`pyreal_assets`] |
//! | what a cell BSP, a physics BSP and a polygon mean | [`pyreal_physics::geom`] |
//! | interior collision and the portal transit | [`pyreal_physics::cell`], `transition::collide` |
//! | the portal walk that decides which cells are seen | `pyreal_engine::cells` |
//!
//! The conversion belongs in the application: `pyreal-physics` declares the shapes it needs and a
//! source trait, and the application connects `pyreal-assets` through free functions. This avoids an
//! orphan-rule problem by keeping conversion outside either library.
//! [`crate::land_source`] supplies that conversion for landblocks; this module supplies it for
//! interior cells.
//!
//! # Why this exists
//!
//! `DatLandSource::env_cell` returned `None` unconditionally, so no interior geometry was ever
//! loaded — which removed **both** the surface physics would collide against and the geometry the
//! renderer would draw. The two symptoms a player reported ("no collision with buildings" and
//! "interiors are invisible from inside") are that one omission.
//!
//! # The trap in the seam
//!
//! [`pyreal_physics::LandSource::env_cell`] only looks up resident cells;
//! it never loads from disk. That is deliberate — it is why physics stops at the
//! edge of the loaded window instead of stalling on I/O. So the loading happens here, on the same
//! path that loads a landblock, and `env_cell` only ever
//! looks in the table this fills.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pyreal_assets::common::{BspKind, BspTree as RawBspTree, Polygon as RawPolygon, VertexArray};
use pyreal_assets::geometry::CellStruct;
use pyreal_assets::{Decode, EnvCell, Environment, GfxObj, Setup};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_physics::geom::bsp::{BspNode, BspNodeKind, BspTree};
use pyreal_physics::geom::{Plane, Polygon, Sphere};
use pyreal_physics::source::{CellPortal, EnvCellGeometry};
use pyreal_physics::{PhysHandle, PhysicsWorld, SetupGeometry};
use pyreal_primitives::{CellId, DataId, Frame, ObjectId, Position, Vec3};

/// The first interior cell id inside a landblock: `0xXXYY0100`. Outdoor land cells occupy
/// `0x0001..=0x0040` of the same 16-bit space.
pub const FIRST_ENV_CELL: u32 = 0x0100;

/// The environment-record id space, `0x0D000000`. `EnvCell::environment` is already widened.
const ENVIRONMENT_SPACE: u32 = 0x0D00_0000;

/// One decoded interior cell, with the cell structure its environment record supplies.
///
/// The pair is what both consumers need: the cell carries the placement frame, the surface list and
/// the portal connections, and the cell struct carries the geometry all of them index into.
#[derive(Debug, Clone)]
pub struct DecodedCell {
    pub id: CellId,
    pub cell: EnvCell,
    /// The environment shared by every cell of its shape, not copied per cell.
    environment: Arc<Environment>,
}

impl DecodedCell {
    /// The cell structure, checked in range when the cell was loaded.
    #[must_use]
    pub fn structure(&self) -> &CellStruct {
        &self.environment.cells[self.cell.cell_struct as usize]
    }
}

/// What one block's worth of loading did. Counted, and **asserted on** by the tests.
///
/// This project has twice lost weeks to a tolerated failure recorded into a number nothing
/// compared. A cell
/// that will not decode is exactly that shape of failure — the world simply has no inside there —
/// so the count is part of the type and the tests assert it is zero over the retail data.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellLoadStats {
    /// Blocks whose landblock-info record named at least one cell.
    pub blocks: u64,
    /// Cells decoded and converted.
    pub loaded: u64,
    /// Ids promised that the cell dat does not carry. Non-zero would
    /// mean the id arithmetic is wrong, not that the data is short.
    pub missing: u64,
    /// Cells whose environment-cell record would not decode.
    pub undecodable: u64,
    /// Cells whose environment record is missing, or whose `cell_struct` index is out of range.
    pub no_environment: u64,
    /// Cells handed back during block release — i.e. taken out of
    /// the visible-cell table because the landblock that stabs them scrolled off the window.
    ///
    /// It is a **counter and not a subtraction** for the reason the rest of this struct is: the
    /// invariant a test can hold is `resident == loaded - released`, and with only `loaded` a
    /// release that removed the wrong cells and a release that removed none are the same reading.
    pub released: u64,
    /// Blocks [`super::land_source::DatLandSource::release_visible_cells`] was asked to release,
    /// including ones that turned out to hold no cells. The denominator for [`Self::released`]:
    /// "released 0 cells over 12 blocks" and "was never called" are different facts.
    pub blocks_released: u64,
}

/// Reads and decodes a landblock's interior cells, memoising the environment records they share.
///
/// One environment holds every cell struct of a building type, so a village of nine identical
/// cottages decodes one environment record and not nine — which is the shared asset cache's own behaviour.
#[derive(Debug, Default)]
pub struct EnvCellLoader {
    // ORDER-OK: a decode memo, only ever looked up.
    environments: HashMap<DataId, Option<Arc<Environment>>>,
    pub stats: CellLoadStats,
}

impl EnvCellLoader {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Take in `other`'s counts and the environments it decoded, as if this loader had done its
    /// work.
    pub fn absorb(&mut self, other: Self) {
        let (s, o) = (&mut self.stats, other.stats);
        s.blocks += o.blocks;
        s.loaded += o.loaded;
        s.missing += o.missing;
        s.undecodable += o.undecodable;
        s.no_environment += o.no_environment;
        s.released += o.released;
        s.blocks_released += o.blocks_released;
        for (id, environment) in other.environments {
            self.environments.entry(id).or_insert(environment);
        }
    }

    /// pull the interior cells of one landblock.
    ///
    /// The ids are `blockId << 16 | (0x0100 + i)` for `i` in `0 .. num_cells` of the landblock info, which is the
    /// bound supplied by the landblock's cell count (`pyreal_assets::world::LandblockInfo`'s own
    /// note: "the client uses it only to bound cell prefetch"). A block with no landblock-info record,
    /// or one whose `num_cells` is zero, has no interior and returns nothing.
    pub fn load_block(&mut self, store: &RetailDatStore, block: u16) -> Vec<DecodedCell> {
        let lbi_id = crate::landblock::lbi_did(block);
        let Ok(bytes) = store.read_typed(DbType::Lbi, lbi_id) else {
            return Vec::new();
        };
        let Ok(lbi) = pyreal_assets::world::LandblockInfo::decode_payload_in(
            store.era_of(lbi_id),
            lbi_id,
            &bytes,
        ) else {
            return Vec::new();
        };
        if lbi.num_cells == 0 {
            return Vec::new();
        }
        self.stats.blocks += 1;
        let mut out = Vec::new();
        for i in 0..lbi.num_cells {
            let id = DataId((u32::from(block) << 16) | (FIRST_ENV_CELL + i));
            match self.load_one(store, id) {
                Ok(d) => {
                    self.stats.loaded += 1;
                    out.push(d);
                }
                Err(CellMiss::Missing) => self.stats.missing += 1,
                Err(CellMiss::Undecodable) => self.stats.undecodable += 1,
                Err(CellMiss::NoEnvironment) => self.stats.no_environment += 1,
            }
        }
        out
    }

    /// One interior cell, by full id, from `store`'s cell file and the environment its portal
    /// holds; `None` when either is missing or will not decode. Not counted: the drawing side
    /// reads another era's record of a cell the world already loaded with this.
    pub fn load_cell(&mut self, store: &RetailDatStore, id: CellId) -> Option<DecodedCell> {
        self.load_one(store, DataId(id.0)).ok()
    }

    fn load_one(&mut self, store: &RetailDatStore, id: DataId) -> Result<DecodedCell, CellMiss> {
        let bytes = store
            .read_typed(DbType::Cell, id)
            .map_err(|_| CellMiss::Missing)?;
        let cell = EnvCell::decode_payload_in(store.era_of(id), id, &bytes)
            .map_err(|_| CellMiss::Undecodable)?;
        let env = self
            .environment(store, cell.environment)
            .ok_or(CellMiss::NoEnvironment)?;
        if env.cells.get(cell.cell_struct as usize).is_none() {
            return Err(CellMiss::NoEnvironment);
        }
        Ok(DecodedCell {
            id: CellId(id.0),
            cell,
            environment: env,
        })
    }

    fn environment(&mut self, store: &RetailDatStore, id: DataId) -> Option<Arc<Environment>> {
        // Interior-cell unpacking widens the stored `u16` with `0x0D000000`; a record outside that space
        // is a decode bug rather than missing data, and is refused rather than read.
        if id.0 & 0xFF00_0000 != ENVIRONMENT_SPACE {
            return None;
        }
        self.environments
            .entry(id)
            .or_insert_with(|| {
                let bytes = store.read_typed(DbType::Environment, id).ok()?;
                Environment::decode_payload_in(store.era_of(id), id, &bytes)
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }
}

/// Why one cell did not load.
enum CellMiss {
    Missing,
    Undecodable,
    NoEnvironment,
}

/// The interior cells of each building of a block, in the building list's order: every cell
/// reached from the building's outdoor portals through the cells' own portals. `cells` are the
/// block's decoded cells; a cell no building reaches (a dungeon's) is in no list.
#[must_use]
pub fn building_cells(
    block: u16,
    buildings: &[pyreal_assets::world::BuildInfo],
    cells: &[DecodedCell],
) -> Vec<Vec<CellId>> {
    let base = u32::from(block) << 16;
    let by_id: HashMap<u32, &DecodedCell> = cells.iter().map(|d| (d.id.0, d)).collect();
    buildings
        .iter()
        .map(|b| {
            let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            let mut todo: Vec<u32> = b
                .portals
                .iter()
                .map(|p| base | u32::from(p.other_cell_id))
                .collect();
            while let Some(id) = todo.pop() {
                let Some(d) = by_id.get(&id) else {
                    continue;
                };
                if !seen.insert(id) {
                    continue;
                }
                for p in &d.cell.portals {
                    if p.other_cell_id != 0xFFFF_FFFF {
                        todo.push(base | (p.other_cell_id & 0xFFFF));
                    }
                }
            }
            seen.into_iter().map(CellId).collect()
        })
        .collect()
}

/// Takes out of `cells`, a block's decoded cells, those sealed off from outdoors: cells that see
/// no outside and that no building leads to, as a dungeon's are. Nothing outside such a cell can
/// see into it or walk into it, so only a block the player is in has a use for them. Returns the
/// ids taken, ascending.
pub fn take_sealed_cells(
    block: u16,
    buildings: &[pyreal_assets::world::BuildInfo],
    cells: &mut Vec<DecodedCell>,
) -> Vec<CellId> {
    let reached: std::collections::BTreeSet<u32> = building_cells(block, buildings, cells)
        .into_iter()
        .flatten()
        .map(|c| c.0)
        .collect();
    let mut sealed = Vec::new();
    cells.retain(|d| {
        let open = d.cell.flags & 1 != 0 || reached.contains(&d.id.0);
        if !open {
            sealed.push(d.id);
        }
        open
    });
    cells.shrink_to_fit();
    sealed.sort_unstable_by_key(|c| c.0);
    sealed
}

/// The vertex positions a polygon names, from its container's own vertex array.
///
/// A cell structure and a graphics-object record both hold a vertex array and index it the same way, which is
/// why this is shared between [`physics_geometry`] and [`gfxobj_physics_bsp`].
fn vertices(va: &VertexArray, p: &RawPolygon) -> Vec<Vec3> {
    p.vertex_ids
        .iter()
        .filter_map(|&i| va.vertices.get(i as usize))
        .map(|v| v.position)
        .collect()
}

/// The decoded dat BSP into the physics BSP, resolving each leaf's polygon **ids** against the
/// pool.
///
/// This conversion also applies to graphics-object records. `'PORT'` is `0x504F5254`.
fn convert_bsp(src: &RawBspTree, polygons: Vec<Polygon>, ids: &[i16]) -> BspTree {
    // ORDER-OK: keyed by the polygon id and only ever looked up.
    let mut by_id: HashMap<i16, u32> = HashMap::new();
    for (i, id) in ids.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: a polygon index; a cell struct has at most a few thousand. Not a float
        // conversion.
        by_id.insert(*id, i as u32);
    }
    let nodes = src
        .nodes
        .iter()
        .map(|n| {
            let kind = match n.leaf_index {
                Some(leaf) => BspNodeKind::Leaf {
                    leaf_index: i32::try_from(leaf).unwrap_or(-1),
                    solid: n.solid == Some(1),
                },
                None if n.tag == 0x504F_5254 => BspNodeKind::Portal,
                None => BspNodeKind::Node,
            };
            BspNode {
                sphere: n
                    .sphere
                    .map_or_else(Sphere::default, |s| Sphere::new(s.center, s.radius)),
                splitting_plane: n.plane.map_or_else(Plane::default, |p| Plane {
                    normal: p.normal,
                    d: p.d,
                }),
                pos_child: n.pos_child,
                neg_child: n.neg_child,
                kind,
                in_polys: n
                    .in_polys
                    .iter()
                    .filter_map(|id| by_id.get(id).copied())
                    .collect(),
            }
        })
        .collect();
    BspTree { nodes, polygons }
}

/// One graphics object's physics BSP in physics shape — the [`physics_geometry`] sibling for the
/// *other* geometry container the client collides against.
///
/// A building's shell is a graphics-object record, not a cell structure: landblock initialization
/// hands the building constructor a `BuildInfo::id`; simple setup creation
/// wraps it in a one-part setup, and object-collision discovery
/// walks this tree on part 0. The conversion itself is the same one the cell path does —
/// a leaf's `in_polys` are polygon **ids** and are resolved against the polygon pool rather than
/// used as indices — which is why both go through [`convert_bsp`].
///
/// `None` for a graphics-object record whose flag bit 0 is clear (no physics polygons and no physics BSP): the
/// client's physics-BSP pointer is then NULL and `find_obj_collisions` returns `OK_TS` without
/// caching the localspace spheres. The caller counts that rather than dropping the building, so a
/// shell that would be intangible is visible in a counter instead of being silently absent.
#[must_use]
pub fn gfxobj_physics_bsp(g: &GfxObj) -> Option<BspTree> {
    let src = g.physics_bsp.as_ref()?;
    if src.nodes.is_empty() {
        return None;
    }
    let polygons: Vec<Polygon> = g
        .physics_polygons
        .iter()
        .map(|p| Polygon::new(vertices(&g.vertex_array, p)))
        .collect();
    let ids: Vec<i16> = g.physics_polygons.iter().map(|p| p.poly_id).collect();
    Some(convert_bsp(src, polygons, &ids))
}

/// The surfaces (`0x08……`) a decoded cell's floors are drawn with: those of its drawn polygons
/// that face up, at no steeper than a floor a body stands on, in id order.
#[must_use]
pub fn floor_surfaces(d: &DecodedCell) -> Vec<u32> {
    let cs = d.structure();
    let mut out: Vec<u32> = cs
        .polygons
        .iter()
        .filter(|p| {
            let v = vertices(&cs.vertex_array, p);
            if v.len() < 3 {
                return false;
            }
            let (a, b, c) = (v[0], v[1], v[2]);
            let (u, w) = (
                Vec3::new(b.x - a.x, b.y - a.y, b.z - a.z),
                Vec3::new(c.x - a.x, c.y - a.y, c.z - a.z),
            );
            let n = Vec3::new(
                u.y * w.z - u.z * w.y,
                u.z * w.x - u.x * w.z,
                u.x * w.y - u.y * w.x,
            );
            let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
            len > 1e-6 && n.z / len >= pyreal_physics::get_walkable_z()
        })
        .filter_map(|p| d.cell.surfaces.get(usize::from(p.pos_surface)).map(|s| s.0))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// One decoded cell as a dungeon map is drawn from it ([`pyreal_physics::DungeonCell`]): its
/// portals' cells and visible cells as the cell stores them, its drawn polygons with the portal
/// tag its cell struct's portal list gives them and the surface each front shows, and its
/// collision polygons.
#[must_use]
pub fn dungeon_cell(d: &DecodedCell) -> pyreal_physics::DungeonCell {
    let cs = d.structure();
    let drawn = cs
        .polygons
        .iter()
        .map(|p| pyreal_physics::DrawnPolygon {
            vertices: vertices(&cs.vertex_array, p),
            portal: cs
                .portals
                .iter()
                .any(|&k| i32::from(k) == i32::from(p.poly_id)),
            surface: d.cell.surfaces.get(usize::from(p.pos_surface)).map(|s| s.0),
        })
        .collect();
    pyreal_physics::DungeonCell {
        id: d.id,
        frame: d.cell.frame,
        portals: d
            .cell
            .portals
            .iter()
            .map(|p| {
                if p.other_cell_id == 0xFFFF_FFFF {
                    0xFFFF
                } else {
                    (p.other_cell_id & 0xFFFF) as u16
                }
            })
            .collect(),
        visible: d.cell.visible_cells.clone(),
        drawn,
        physics: cs
            .physics_polygons
            .iter()
            .map(|p| vertices(&cs.vertex_array, p))
            .collect(),
        static_objects: d
            .cell
            .static_objects
            .iter()
            .filter(|o| o.id != DataId(0))
            .map(|o| (o.id, o.frame))
            .collect(),
    }
}

/// The corners of `polygon` of the cell structure `cs`, in the cell's own space.
#[must_use]
pub fn corners(cs: &CellStruct, polygon: &RawPolygon) -> Vec<Vec3> {
    vertices(&cs.vertex_array, polygon)
}

/// One decoded cell as [`pyreal_physics::LandSource`] wants it.
///
/// Three details of the cell's serialized layout are load-bearing:
///
/// * `other_cell_id` is stored as the **low 16 bits** and has to be OR-ed with the landblock base;
///   the leads-outside flag (bit 2) is already resolved to `0xFFFFFFFF` by the dat decoder.
/// * `portal_side = ((~flags) >> 1) & 1` — it is 1 when bit 1 is **clear**. Getting this backwards
///   inverts every "which way does this doorway face" test.
/// * A portal's `polygon_id` is an index into the cell struct's polygon array
///   (resolved to `polygons + id`), not the polygon's stored `poly_id`.
#[must_use]
pub fn physics_geometry(d: &DecodedCell) -> EnvCellGeometry {
    let cs = d.structure();
    let block = d.id.0 & 0xFFFF_0000;
    let portals = cell_portals(d);

    let physics_polygons: Vec<Polygon> = cs
        .physics_polygons
        .iter()
        .map(|p| Polygon::new(vertices(&cs.vertex_array, p)))
        .collect();
    let physics_ids: Vec<i16> = cs.physics_polygons.iter().map(|p| p.poly_id).collect();
    let physics_bsp = (!cs.physics_bsp.nodes.is_empty()).then(|| {
        Arc::new(convert_bsp(
            &cs.physics_bsp,
            physics_polygons.clone(),
            &physics_ids,
        ))
    });
    // The cell BSP's nodes carry no polygons at all (`BspKind::Cell` reads nothing after the
    // children), and `point_inside_cell_bsp` / `sphere_intersects_cell_bsp` read only the
    // splitting planes, so its polygon pool is empty by construction rather than by omission.
    debug_assert!(matches!(BspKind::Cell, BspKind::Cell));
    let cell_bsp = (!cs.cell_bsp.nodes.is_empty())
        .then(|| Arc::new(convert_bsp(&cs.cell_bsp, Vec::new(), &[])));

    EnvCellGeometry {
        id: d.id,
        frame: d.cell.frame,
        portals,
        physics_polygons,
        physics_bsp,
        cell_bsp,
        // The cell's stab-list reference is stored as low 16 bits, like every other cell reference here.
        stab_list: d
            .cell
            .visible_cells
            .iter()
            .map(|&c| CellId(block | u32::from(c)))
            .collect(),
        // Environment-cell unpacking stores `flags & 1` into the cell's seen-outside flag.
        seen_outside: d.cell.flags & 1 != 0,
        holds_without_portals: false,
        static_objects: d
            .cell
            .static_objects
            .iter()
            .map(|o| (o.id, o.frame))
            .collect::<Vec<(DataId, Frame)>>(),
    }
}

/// A cell's portals in physics shape: [`physics_geometry`]'s, shared with the static
/// cross-cell search's lighter cells.
fn cell_portals(d: &DecodedCell) -> Vec<CellPortal> {
    let cs = d.structure();
    let block = d.id.0 & 0xFFFF_0000;
    d.cell
        .portals
        .iter()
        .filter_map(|p| {
            let poly = cs.polygons.get(p.polygon_id as usize)?;
            Some(CellPortal {
                other_cell_id: if p.other_cell_id == 0xFFFF_FFFF {
                    0xFFFF_FFFF
                } else {
                    block | (p.other_cell_id & 0xFFFF)
                },
                portal: Polygon::new(vertices(&cs.vertex_array, poly)),
                portal_side: (!p.flags >> 1) & 1 != 0,
                other_portal_id: i32::from(p.other_portal_id),
                exact_match: p.flags & 1 != 0,
            })
        })
        .collect()
}

// -------------------------------------------------------------------------------------------
// The objects a cell bakes in
// -------------------------------------------------------------------------------------------

/// One static-object placement, with the cell that owns it.
///
/// **The frame is in the landblock's space, not the cell's.**
/// Static-object initialization hands `static_object_frames[i]` straight to object creation,
/// which writes it into `position.frame` — the same
/// space every other `Position` in the block uses — so it is **not** composed with
/// the cell frame. Measured over the training-dungeon block `0x8602`, whose cell `0x86020102`
/// sits at `(160, -230, -12)` and whose three statics sit at `(158.998, -228.986, -6.806)`,
/// `(156.570, -231.001, -11.995)` and `(158.951, -234.053, -11.995)`: neighbours of the cell
/// origin, not offsets from it.
///
/// **It has a second producer**, and it is the same three steps in a different function:
/// land-scene collection and static-object initialization both end in object creation, adding
/// the object to the cell and registering it as a static object, with a
/// **outdoor land cell** as the cell rather than an environment cell. So a tree and a dungeon chair are the
/// same record here; only [`Self::cell`] says which kind of cell it was added to, and
/// [`Self::scale`] is non-1 only for the scenery half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellStatic {
    /// The environment cell — or the outdoor land cell — this object was added to.
    pub cell: CellId,
    /// `static_object_ids[i]` — a `0x02……` setup-record id, or a `0x01……` graphics-object id
    /// that object creation wraps in a simple setup.
    pub id: DataId,
    /// `static_object_frames[i]`, block-local.
    pub frame: Frame,
    /// The object's internal scale setter receives this argument.
    ///
    /// **1.0 for everything but generated scenery.** Interior and landblock static-object
    /// initialization never set the scale, so those objects keep the constructor's 1.0.
    /// Scenery generation applies the object description's random scale draw after adding
    /// the object to its cell, and adding it is what registers it in the cells it reaches. So
    /// the registration ([`CellStaticObjects::init`], [`static_cross_cells`]) sets the frame,
    /// crosses the cells and only then sets the scale.
    pub scale: f32,
}

/// Every object one decoded cell bakes in, in the dat's own order.
///
/// Static-object initialization skips an id of zero (`static_objects[i] = NULL`) and this does
/// the same, which is why the vector can be shorter than `num_static_objects`.
#[must_use]
pub fn cell_statics(d: &DecodedCell) -> Vec<CellStatic> {
    d.cell
        .static_objects
        .iter()
        .filter(|o| o.id != DataId(0))
        .map(|o| CellStatic {
            cell: d.id,
            id: o.id,
            frame: o.frame,
            scale: 1.0,
        })
        .collect()
}

/// A static placement's collision half with its parts: the setup record's, or the simple setup
/// a `0x01……` graphics-object id is wrapped in. `None` for a record that is missing or will not
/// decode.
#[must_use]
pub fn static_geometry(
    store: &RetailDatStore,
    id: DataId,
    stats: &mut crate::setup::SetupPartStats,
) -> Option<SetupGeometry> {
    if id.0 >> 24 == 0x01 {
        // A graphics-object id is a legal object-creation argument through simple setup
        // construction, and 522 of the training dungeon's placements are one.
        return crate::setup::simple_setup_geometry(store, id, stats);
    }
    let bytes = store.read_typed(DbType::Setup, id).ok()?;
    let s = Setup::decode_payload_in(store.era_of(id), id, &bytes).ok()?;
    Some(crate::setup::setup_geometry_with_parts(store, &s, stats))
}

/// The cells a static placement is registered in when it is added to its cell: its own cell
/// first, then every cell its geometry reaches, each with whether that cell was resident.
///
/// This is the **static** cross-cell calculation, which is not the moving one. A static whose
/// parts carry no physics BSP but whose setup has cylinder spheres hands those spheres to the
/// cell-list search; **every other static**, including one with only collision spheres or none,
/// takes the bounding-box search over its parts. (A moving object without either takes its
/// sorting sphere instead.) The bounding-box search walks each reached interior cell's portals:
/// a part whose sphere reaches a portal plane and whose box is not wholly on the cell's side of
/// it carries the object into the cell beyond, and an outdoor portal adds every land cell the
/// parts' boxes cover.
///
/// The cells are what both halves of the object read: collision tests it in each of them, and
/// each of them draws its parts with its own objects. So a lamp in a room whose box reaches out
/// through the doorway is drawn by the land cells outside as well as by the room, and a body in
/// those land cells meets it. The rule is the physics crate's
/// ([`pyreal_physics::cell::CellResolver::find_static_cell_list`]), the one
/// [`CellStaticObjects::init`] registers the collision body by.
///
/// [`CellStatic::scale`] does not enter it: the placement is registered before it is scaled, so
/// its parts are posed at their setup-sized offsets.
#[must_use]
pub fn static_cross_cells(
    land: &dyn pyreal_physics::LandSource,
    geometry: &SetupGeometry,
    s: &CellStatic,
) -> Vec<(CellId, bool)> {
    let pos = Position::new(s.cell, s.frame);
    let mut arr = pyreal_physics::cell::CellArray::new();
    pyreal_physics::cell::CellResolver::new(land).find_static_cell_list(
        &pos,
        geometry,
        (geometry.caches_physics_bsp(), 1.0, None),
        &mut arr,
    );
    arr.cells
        .iter()
        .map(|c| (c.cell_id, c.cell.is_some()))
        .collect()
}

/// One resident landblock as [`static_cross_cells`] needs it while the block is being built:
/// its own land cells, its interior cells and the interior cells each of its buildings opens
/// onto. Nothing outside the block is resident.
///
/// A static is added to its cell while the block it belongs to is being initialized, and the
/// cells it can reach are that block's: an interior cell's portals only ever lead to cells of
/// the same block or outdoors, and the land cells an outdoor portal adds are the ones the
/// placement's boxes cover, around the doorway it crossed.
///
/// The interior cells carry only what the cell search reads: the frame, the portals, the cell
/// BSP and the stab list. Their collision meshes are left out.
pub struct BlockCellSource<'a> {
    block: pyreal_primitives::LandblockId,
    land: Option<Arc<pyreal_physics::LandblockCollision>>,
    table: &'a [f32; pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN],
    // ORDER-OK: a lookup keyed by cell id, never iterated.
    cells: HashMap<u32, Arc<EnvCellGeometry>>,
    /// The interior cells behind each land cell's building, as building initialization wires
    /// them: the land cell is the one the building's origin falls in.
    building_cells: BTreeMap<u32, Vec<CellId>>,
}

/// The cell BSPs of environment cell structures, by `(environment, structure index)`: every
/// cell built on one structure shares its tree.
// ORDER-OK: a decode memo, only ever looked up.
pub type CellBspMemo = HashMap<(DataId, u16), Option<Arc<BspTree>>>;

impl std::fmt::Debug for BlockCellSource<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockCellSource")
            .field("block", &self.block)
            .field("cells", &self.cells.len())
            .finish_non_exhaustive()
    }
}

impl<'a> BlockCellSource<'a> {
    /// `land` is the block's own land geometry, `None` when the block has none, which leaves its
    /// land cells unresident. `memo` keeps the cell BSPs from one block to the next.
    #[must_use]
    pub fn new(
        block: pyreal_primitives::LandblockId,
        land: Option<Arc<pyreal_physics::LandblockCollision>>,
        table: &'a [f32; pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN],
        (decoded, buildings): (&[DecodedCell], &[pyreal_assets::world::BuildInfo]),
        memo: &mut CellBspMemo,
    ) -> Self {
        let mut building_cells: BTreeMap<u32, Vec<CellId>> = BTreeMap::new();
        for b in buildings {
            let mut cell = block.cell(1);
            let mut origin = b.frame.origin;
            if !pyreal_physics::landdefs::adjust_to_outside(&mut cell, &mut origin) {
                continue;
            }
            let entry = building_cells.entry(cell.0).or_default();
            for p in &b.portals {
                let id = CellId((u32::from(block.0) << 16) | u32::from(p.other_cell_id));
                if !entry.contains(&id) {
                    entry.push(id);
                }
            }
        }
        let cells = decoded
            .iter()
            .map(|d| {
                let cell_bsp = memo
                    .entry((d.cell.environment, d.cell.cell_struct))
                    .or_insert_with(|| {
                        (!d.structure().cell_bsp.nodes.is_empty()).then(|| {
                            Arc::new(convert_bsp(&d.structure().cell_bsp, Vec::new(), &[]))
                        })
                    })
                    .clone();
                (d.id.0, Arc::new(registration_geometry(d, cell_bsp)))
            })
            .collect();
        Self {
            block,
            land,
            table,
            cells,
            building_cells,
        }
    }
}

/// [`physics_geometry`] reduced to what the cell search reads: the frame, the portals, the
/// cell BSP and the stab list.
fn registration_geometry(d: &DecodedCell, cell_bsp: Option<Arc<BspTree>>) -> EnvCellGeometry {
    EnvCellGeometry {
        id: d.id,
        frame: d.cell.frame,
        portals: cell_portals(d),
        physics_polygons: Vec::new(),
        physics_bsp: None,
        cell_bsp,
        // The cell-list search drops a cell a static's spheres reach unless it is in the
        // static's own cell's stab list.
        stab_list: d
            .cell
            .visible_cells
            .iter()
            .map(|&c| CellId((d.id.0 & 0xFFFF_0000) | u32::from(c)))
            .collect(),
        seen_outside: d.cell.flags & 1 != 0,
        holds_without_portals: false,
        static_objects: Vec::new(),
    }
}

impl pyreal_physics::LandSource for BlockCellSource<'_> {
    fn landblock(
        &self,
        id: pyreal_primitives::LandblockId,
    ) -> Option<Arc<pyreal_physics::LandblockCollision>> {
        (id == self.block).then(|| self.land.clone()).flatten()
    }

    fn height_table(&self) -> &[f32; pyreal_physics::globals::LAND_HEIGHT_TABLE_LEN] {
        self.table
    }

    fn env_cell(&self, cell: CellId) -> Option<Arc<EnvCellGeometry>> {
        self.cells.get(&cell.0).cloned()
    }

    fn building_cells(&self, cell: CellId) -> Vec<CellId> {
        self.building_cells
            .get(&cell.0)
            .cloned()
            .unwrap_or_default()
    }
}

/// Whether physics has been given the cell a placement names — the one predicate the client does
/// not need, because in retail both static-object initializers are methods on the thing they add
/// to. It is split in two because a land cell and an interior cell are resident for different
/// reasons.
///
/// * an interior cell (`index >= 0x0100`) uses visible-interior lookup;
/// * an outdoor land cell (`index` in `1..=0x40`) uses landblock cell lookup,
///   which requires a resident landblock.
fn cell_is_resident(world: &PhysicsWorld, cell: CellId) -> bool {
    let index = cell.0 & 0xFFFF;
    if index >= FIRST_ENV_CELL {
        return pyreal_physics::LandSource::env_cell(world.land(), cell).is_some();
    }
    if !(1..=0x40).contains(&index) {
        return false;
    }
    // LINT-OK: the high half of a cell id is the landblock id, by construction two bytes.
    let block = pyreal_primitives::LandblockId((cell.0 >> 16) as u16);
    pyreal_physics::LandSource::landblock(world.land(), block).is_some()
}

/// What [`CellStaticObjects::init`] did. Counted, and **asserted on** by the tests.
///
/// Every field after `created` records a placement that is **not** solid. The tests must compare
/// those counts rather than tolerate silent failures: without them, 644 objects a person expects
/// to see can be read out of the dat and dropped in silence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellStaticStats {
    /// Placements offered, i.e. summed over the cells, minus the
    /// zero ids static-object initialization itself skips.
    pub placements: u64,
    /// Creating `(id, 0, 0)` and adding the object to the cell puts bodies in a cell's lists.
    pub created: u64,
    /// The cell would not resolve through the world, so the object stayed
    /// out of every list. Non-zero means a cell was baked for the draw that physics has not been
    /// given, which is a wiring bug rather than bad data.
    pub unplaced: u64,
    /// A `0x01……` graphics-object id gives it no spheres and only
    /// the gfxobj's physics BSP, which is the `HAS_PHYSICS_BSP_PS (0x10000)` branch
    /// the sphere-only path omits.
    ///
    /// This is zero on the normal path and non-zero only with `--no-mesh-collision`, which is the
    /// control that turns part loading off. The counter is what a reader compares the two runs on.
    pub simple_setup: u64,
    /// A setup record that is missing or would not decode. A layout bug, not bad input.
    pub undecodable: u64,
    /// A body was created and its setup record carries **no** collision spheres. In the client an object like
    /// this is tested against its cylspheres or its parts' physics BSP; here
    /// `cell_find_obj_collisions` runs its (empty) sphere list and it is intangible. It is drawn,
    /// and it is in the cell lists, so adding the missing collision arms makes it solid without
    /// changing this registration path.
    pub intangible: u64,
    /// Bodies whose part arrays contain physics BSPs, so collision checking
    /// walks those parts' BSPs.
    pub bsp_arm: u64,
    /// Of those, the ones with no collision sphere at all, which would be wholly intangible
    /// without part loading.
    pub bsp_arm_without_spheres: u64,
    /// Bodies with no part BSP but a nonzero cylinder-sphere count,
    /// so object-collision checking takes the cylinder-sphere arm.
    pub cylsphere_arm: u64,
    /// Bodies destroyed by [`CellStaticObjects::release_block`] — the
    /// object-release half of environment-cell flushing.
    ///
    /// `created - destroyed` is [`CellStaticObjects::len`], and the tests assert that identity:
    /// a release that destroyed the handles without taking them out of the table, or took them
    /// out without destroying them, reads the same in `len` alone.
    pub destroyed: u64,
    /// Cells [`CellStaticObjects::release_block`] took out of its own tables, whether or not any
    /// of them held a body. The denominator for [`Self::destroyed`].
    pub cells_released: u64,
}

/// The bodies of every interior cell's baked objects.
///
/// The interior sibling of `pyreal_client_runtime::object_physics::ObjectPhysics`, and deliberately much
/// smaller: a cell static never moves, is never destroyed by the server and carries no `ObjDesc`,
/// so there is no diff to take. It is created once per cell, when the block that owns the cell is
/// baked, and destroyed with that block.
///
/// **Static object creation uses `(id, 0, 0)`** — object id **0** and `dynamic = 0`, both read out of
/// static-object initialization itself. The client's static objects are consequently *not* in
/// its object table. This build's physics-world creation API has no way to say so, so every one of
/// them is inserted under the key `0` and the last one wins. That is inert rather than wrong:
/// the physics sweep calls `update_object`, `update_object` calls `set_active`, and
/// activation refuses a `STATIC_PS` object — so the one entry under key
/// `0` is stepped and does nothing, exactly as all 644 of them would. It does not disturb contract
/// item 7.3 either: a `LongHash` insert moves no other key, so the sweep order of the objects that
/// *are* the client's is unchanged and only an inert step is added ahead of them.
#[derive(Debug)]
pub struct CellStaticObjects {
    /// setup record's collision half, memoised. A dungeon places the same chair forty-one times.
    /// `None` is cached too.
    geometry: BTreeMap<u32, Option<Arc<SetupGeometry>>>,
    /// The live bodies, by the cell that owns them, so a block's cells can be released together.
    handles: BTreeMap<u32, Vec<PhysHandle>>,
    /// Cells already initialised. Separate from `handles` because a cell every one of whose
    /// statics is refused still has to count as done, or a re-mesh re-counts it for ever.
    done: std::collections::BTreeSet<u32>,
    pub stats: CellStaticStats,
    /// What loading those setups' parts did.
    pub part_stats: crate::setup::SetupPartStats,
    /// `SceneConfig::mesh_collision`; clear, no part is loaded and every object falls to its
    /// spheres. **Read once per setup**, at the
    /// memoised load, so flipping it mid-run would leave the cache behind — nothing does.
    pub mesh_collision: bool,
}

impl Default for CellStaticObjects {
    fn default() -> Self {
        Self {
            geometry: BTreeMap::new(),
            handles: BTreeMap::new(),
            done: std::collections::BTreeSet::new(),
            stats: CellStaticStats::default(),
            part_stats: crate::setup::SetupPartStats::default(),
            mesh_collision: true,
        }
    }
}

impl CellStaticObjects {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many bodies are live.
    #[must_use]
    pub fn len(&self) -> usize {
        self.handles.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handles.is_empty()
    }

    /// Initialize static objects for a set of placements.
    ///
    /// ```text
    /// for i in 0 .. num_static_objects:
    ///     if static_object_ids[i] == 0: static_objects[i] = NULL; continue
    ///     static_objects[i] = make_object(static_object_ids[i], 0, 0)
    ///     add_object_to_cell(static_objects[i], this, &static_object_frames[i])
    /// ```
    ///
    /// Adding an object to a cell is `enter_cell` + `position.frame = frame` + the static
    /// cross-cell calculation ([`PhysicsWorld::calc_cross_cells_static`], the rule
    /// [`static_cross_cells`] gives the draw), so the three lines below are the whole of it. It is
    /// not the moving object's calculation: a static with neither a part physics mesh nor
    /// cylinder spheres is registered by its parts' boxes, not by its sorting sphere, and collision
    /// tests it in exactly the cells those boxes reach.
    ///
    /// A cell is skipped if it is already registered, so this is idempotent per cell: a landblock
    /// window slot that is re-meshed for a LOD change must not stack a second body on every chair.
    ///
    /// # What the return value is
    ///
    /// `static_objects`, index-parallel with the placements it was handed, which is the client's
    /// own array. Static-object initialization walks the three arrays together:
    /// for each index it makes the object from `static_object_ids[i]`, stores the pointer in
    /// `static_objects[i]`, and adds it to the cell at `static_object_frames[i]`; a zero id
    /// leaves `static_objects[i]` NULL.
    ///
    /// The **index** is the key: `static_object_ids[i]`, `static_object_frames[i]` and
    /// `static_objects[i]` are one placement. Its single created object owns both the rendered
    /// parts and the physics body, and successful setup queues the setup's `default_script`
    /// during that same construction. The outdoor half preserves the same object identity by
    /// creating it, adding it to the cell, and only then appending it to `static_objects`.
    /// That append is reached **only** when land-cell lookup succeeds; when lookup fails,
    /// the just-created object is destroyed
    /// straight away.
    ///
    /// This build splits that one pointer in two — the collision body here, the script's
    /// `MotionDriver` in `crate::particles::EmitterHost` — so the index has to be carried
    /// explicitly. `None` is the client's `static_objects[i] = NULL`: a zero id, a refused setup,
    /// a cell physics has not been given, or a cell this call skipped because it was already
    /// registered.
    pub fn init(
        &mut self,
        store: &RetailDatStore,
        world: &mut PhysicsWorld,
        statics: &[CellStatic],
    ) -> Vec<Option<PhysHandle>> {
        let mesh_collision = self.mesh_collision;
        self.init_with(
            &mut |id, stats| load_static_geometry(store, id, mesh_collision, stats),
            world,
            statics,
        )
    }

    /// [`Self::init`] with each placement's collision half read through `geometry` rather than
    /// from a dat store, for a host that keeps its own setup cache over its own dat reader (the
    /// server). `geometry` is asked once per id, as the store is; `None` counts the placement as
    /// undecodable. Everything else, the registration rule included, is [`Self::init`]'s.
    pub fn init_with(
        &mut self,
        geometry: &mut dyn FnMut(
            DataId,
            &mut crate::setup::SetupPartStats,
        ) -> Option<Arc<SetupGeometry>>,
        world: &mut PhysicsWorld,
        statics: &[CellStatic],
    ) -> Vec<Option<PhysHandle>> {
        // `static_objects`, one slot per placement, all NULL until object creation fills them.
        let mut made: Vec<Option<PhysHandle>> = vec![None; statics.len()];
        // The cells that are new, taken first so that a cell counts as done even if every one of
        // its placements is refused below — otherwise a re-mesh re-counts it for ever.
        let fresh: Vec<(usize, CellStatic)> = statics
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, s)| !self.done.contains(&s.cell.0))
            .collect();
        for (_, s) in &fresh {
            self.done.insert(s.cell.0);
        }
        for (slot, s) in &fresh {
            self.stats.placements += 1;
            if s.id.0 >> 24 != 0x02 && !(s.id.0 >> 24 == 0x01 && self.mesh_collision) {
                // See `CellStaticStats::simple_setup`.
                self.stats.simple_setup += 1;
                continue;
            }
            let Some(geometry) = self.setup_geometry(geometry, s.id) else {
                self.stats.undecodable += 1;
                continue;
            };
            // The client cannot reach this: static-object initialization is a method *on* the
            // cell, so
            // the cell it adds to is by construction resident. Here the draw side and the physics
            // side load cells on two different paths, and an object added to a cell the land
            // source has never seen would register no shadow and silently not be there — so the
            // client's visible-cell lookup is asked
            // first and a miss is counted.
            //
            // **The outdoor arm.** A land cell is not an environment cell and
            // `LandSource::env_cell` will never answer for one; the client's own predicate for
            // the scenery/statics path is land-cell lookup: "is this
            // landblock resident and is the index in `1..=64`".
            // A missing landscape block is exactly `LandSource::landblock` answering `None`.
            if !cell_is_resident(world, s.cell) {
                self.stats.unplaced += 1;
                continue;
            }
            // A setup with no spheres but a part BSP is **not** intangible. Object-collision
            // checking takes the BSP arm whenever the part array contains a physics BSP, whatever
            // the sphere count. The middle arm means a setup with a cylinder-sphere collider and
            // nothing else is not intangible either.
            let intangible = geometry.spheres.is_empty()
                && !geometry.caches_physics_bsp()
                && geometry.cyl_spheres.is_empty();
            if geometry.caches_physics_bsp() {
                self.stats.bsp_arm += 1;
                if geometry.spheres.is_empty() {
                    self.stats.bsp_arm_without_spheres += 1;
                }
            } else if !geometry.cyl_spheres.is_empty() {
                self.stats.cylsphere_arm += 1;
            }
            // Object creation with `(id, 0, 0)`: object id 0, and not dynamic — so
            // `PhysicsObj::new` raises
            // `STATIC_PS`, which is what `find_obj_collisions` reports a hit against as
            // *environment* rather than as an object.
            let h = world.create(ObjectId(0), geometry, false);
            // Add the object to this cell at the frame. The cell is named directly rather than
            // resolved from the frame: the dat says which cell bakes the object in, and
            // outdoor-coordinate adjustment would answer with the land cell the dungeon is under.
            world.enter_cell(h, s.cell);
            if let Some(o) = world.get_mut(h) {
                o.set_frame(s.frame);
                o.position = Position::new(s.cell, s.frame);
            }
            // Adding the object to its cell registers it, with the parts posed at the
            // constructor's scale of 1.
            world.calc_cross_cells_static(h);
            // The object's internal scale setter, which the scenery half runs after adding the
            // object to its cell and before listing it as a static object. So scaled scenery is
            // registered by its parts' setup-sized offsets (and the unscaled cylinder spheres any
            // static is registered by), while collision with it is at its scale.
            if let Some(o) = world.get_mut(h) {
                o.scale = s.scale;
            }
            self.handles.entry(s.cell.0).or_default().push(h);
            // `static_objects[i] = obj`: the placement's own slot, so
            // that the script half of the same physics object can find its body again.
            made[*slot] = Some(h);
            self.stats.created += 1;
            if intangible {
                self.stats.intangible += 1;
            }
        }
        made
    }

    /// Release the bodies of every cell in one landblock when the cells go.
    ///
    /// Called from `pyreal_scene::world_scene::WorldScene::release_block_interiors`, the middle step of
    /// releasing an
    /// entire land block.
    ///
    /// **What survives, and it is the reason a return visit is cheap**: [`Self::geometry`], the
    /// memoised setup-record/graphics-object collision halves. That memo belongs to the shared asset cache, not the cell —
    /// the client's `flush_cells` releases the environment cell and its objects and leaves the database cache
    /// holding every decoded record they were built from, which is why adding a visible cell
    /// on a return visit uses a cache hit and not a disk read. Clearing
    /// it here would be a *different* build from the client's, and a slower one.
    ///
    /// Returns how many bodies were destroyed.
    pub fn release_block(&mut self, world: &mut PhysicsWorld, block: u16) -> u64 {
        let base = u32::from(block) << 16;
        let cells: Vec<u32> = self
            .done
            .iter()
            .copied()
            .filter(|c| c & 0xFFFF_0000 == base)
            .collect();
        let mut gone = Vec::new();
        for c in cells {
            self.done.remove(&c);
            self.stats.cells_released += 1;
            gone.extend(self.handles.remove(&c).unwrap_or_default());
        }
        // One pass over the cells for the whole block.
        world.destroy_all(&gone);
        let destroyed = u64::try_from(gone.len()).unwrap_or(u64::MAX);
        self.stats.destroyed += destroyed;
        destroyed
    }

    /// One placement's collision half, memoised, or `None` for anything that cannot produce one.
    fn setup_geometry(
        &mut self,
        geometry: &mut dyn FnMut(
            DataId,
            &mut crate::setup::SetupPartStats,
        ) -> Option<Arc<SetupGeometry>>,
        id: DataId,
    ) -> Option<Arc<SetupGeometry>> {
        if let Some(hit) = self.geometry.get(&id.0) {
            return hit.clone();
        }
        let loaded = geometry(id, &mut self.part_stats);
        self.geometry.insert(id.0, loaded.clone());
        loaded
    }
}

/// The heights (metres over the object's origin) a drawn trunk is measured in: four short bands up
/// to a character's height and a little over, so a leaning or tapering trunk is followed.
pub const TRUNK_BANDS: [(f32, f32); 4] = [(0.0, 0.6), (0.6, 1.2), (1.2, 1.8), (1.8, 2.4)];

/// A tree trunk as an art pack draws it, solid beside the object's own collision: in each of
/// [`TRUNK_BANDS`], the trunk's middle (object space, metres) and its radius there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnTrunk {
    pub bands: [(f32, f32, f32); 4],
}

/// The drawn trunks by object id, while a pack that draws them is in use.
static DRAWN_TRUNKS: std::sync::RwLock<Option<Arc<BTreeMap<u32, DrawnTrunk>>>> =
    std::sync::RwLock::new(None);

/// Sets (or with `None` clears) the trunks the client collides with as well as the objects' own
/// collision. Read when an object's collision is first loaded, so it is set before the world is
/// built; a host that never sets it (the server) keeps retail's shapes alone.
pub fn set_drawn_trunks(trunks: Option<Arc<BTreeMap<u32, DrawnTrunk>>>) {
    if let Ok(mut t) = DRAWN_TRUNKS.write() {
        *t = trunks;
    }
}

/// The drawn trunk of object `id`, if one is set.
#[must_use]
pub fn drawn_trunk(id: u32) -> Option<DrawnTrunk> {
    DRAWN_TRUNKS.read().ok()?.as_ref()?.get(&id).copied()
}

/// `g` with `trunk`'s stack of short upright cylinders, one a band, added to its own collision
/// where `g` has a trunk (cylinders or a physics mesh), so either one blocks: the lowest reaching
/// down to the lowest of its cylinders, the highest up to the top of its highest, or its own height
/// over the ground for a mesh. A band one of its cylinders already holds is left out; `None` when
/// nothing is added.
#[must_use]
pub fn with_drawn_trunk(g: &SetupGeometry, trunk: DrawnTrunk) -> Option<SetupGeometry> {
    if g.cyl_spheres.is_empty() && !g.has_physics_bsp {
        return None;
    }
    let (low, high) = if g.cyl_spheres.is_empty() {
        (0.0, if g.height > 0.0 { g.height } else { 3.0 })
    } else {
        let low = g
            .cyl_spheres
            .iter()
            .map(|c| c.low_pt.z)
            .fold(f32::INFINITY, f32::min);
        let high = g
            .cyl_spheres
            .iter()
            .map(|c| c.low_pt.z + c.height)
            .fold(f32::NEG_INFINITY, f32::max);
        (low, high)
    };
    let last = TRUNK_BANDS.len() - 1;
    let mut out = g.clone();
    out.added_cyl_spheres = TRUNK_BANDS
        .iter()
        .zip(trunk.bands)
        .enumerate()
        .filter_map(|(k, (&(b0, b1), (x, y, radius)))| {
            let bottom = if k == 0 { low.min(b0) } else { b0 };
            let top = if k == last { high.max(b1) } else { b1 };
            (top > bottom && radius > 0.0).then_some(pyreal_physics::geom::CylSphere {
                low_pt: Vec3::new(x, y, bottom),
                radius,
                height: top - bottom,
            })
        })
        .filter(|b| !g.cyl_spheres.iter().any(|c| holds(c, b)))
        .collect();
    (!out.added_cyl_spheres.is_empty()).then_some(out)
}

/// Whether cylinder `c` holds all of `b`, so `b` adds nothing to it.
fn holds(c: &pyreal_physics::geom::CylSphere, b: &pyreal_physics::geom::CylSphere) -> bool {
    let off =
        pyreal_primitives::num::math::hypotf(b.low_pt.x - c.low_pt.x, b.low_pt.y - c.low_pt.y);
    off + b.radius <= c.radius + 1e-3
        && b.low_pt.z >= c.low_pt.z - 1e-3
        && b.low_pt.z + b.height <= c.low_pt.z + c.height + 1e-3
}

/// One placement's collision half out of the dat store, as [`CellStaticObjects::init`] reads it.
fn load_static_geometry(
    store: &RetailDatStore,
    id: DataId,
    mesh_collision: bool,
    stats: &mut crate::setup::SetupPartStats,
) -> Option<Arc<SetupGeometry>> {
    // **With the parts**, so a table's own mesh is what the body meets. The same
    // loader the object stream uses (`crate::setup`), because a chair baked into a
    // cell and a door sent by the server are the same physics object to the client.
    let g = if mesh_collision || id.0 >> 24 == 0x01 {
        static_geometry(store, id, stats)
    } else {
        store
            .read_typed(DbType::Setup, id)
            .ok()
            .and_then(|b| Setup::decode_payload_in(store.era_of(id), id, &b).ok())
            .map(|s| crate::setup::setup_geometry(&s))
    }?;
    let caps = crate::camera_caps::camera_caps(store, id, &g);
    Some(Arc::new(with_drawn_shapes(g, drawn_trunk(id.0), caps)))
}

/// `g` with what is drawn added: the camera's `caps`, and the drawn trunk unless there are caps,
/// as a giant mushroom keeps retail's stem.
fn with_drawn_shapes(
    g: SetupGeometry,
    trunk: Option<DrawnTrunk>,
    caps: Vec<pyreal_physics::geom::CylSphere>,
) -> SetupGeometry {
    let mut g = match trunk {
        Some(t) if caps.is_empty() => with_drawn_trunk(&g, t).unwrap_or(g),
        _ => g,
    };
    g.camera_cyl_spheres = caps;
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ported from Dereth f8842cd4c.
    /// Two loaders that each read some blocks, one taken into the other, hold what one loader that
    /// read them all holds: the same counts. Taken into it again, the environments it had are
    /// kept. Fixture: the training dungeon, Holtburg's buildings and two dungeons.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn loaders_put_together_count_what_one_loader_counts() {
        let store = pyreal_dat::testing::open_store().expect("the retail dats");
        let (first, second) = ([0x8602_u16, 0xA9B4], [0x7F03_u16, 0x01D9]);
        let mut one = EnvCellLoader::new();
        let mut a = EnvCellLoader::new();
        let mut b = EnvCellLoader::new();
        let mut cells = (Vec::new(), Vec::new());
        for &block in &first {
            cells.0.extend(one.load_block(&store, block));
            cells.1.extend(a.load_block(&store, block));
        }
        for &block in &second {
            cells.0.extend(one.load_block(&store, block));
            cells.1.extend(b.load_block(&store, block));
        }
        a.absorb(b);
        assert!(one.stats.loaded > 0, "there are cells to count");
        assert_eq!(a.stats, one.stats);
        assert_eq!(cells.0.len(), cells.1.len());
        // And what it decoded then is decoded as it was.
        let again = a.load_block(&store, first[0]);
        assert_eq!(
            again.len(),
            EnvCellLoader::new().load_block(&store, first[0]).len()
        );
    }

    /// A dungeon's cells built on one structure read that structure from their shared
    /// environment instead of each holding a copy. Fixture: the 0x019E dungeon.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn cells_of_one_shape_share_its_structure() {
        let store = pyreal_dat::testing::open_store().expect("the retail dats");
        let cells = EnvCellLoader::new().load_block(&store, 0x019E);
        let mut seen: HashMap<(DataId, u16), *const CellStruct> = HashMap::new();
        let mut shared = 0;
        for d in &cells {
            let key = (d.cell.environment, d.cell.cell_struct);
            let at: *const CellStruct = d.structure();
            if let Some(&first) = seen.get(&key) {
                assert_eq!(first, at, "cell {:08X}", d.id.0);
                shared += 1;
            } else {
                seen.insert(key, at);
            }
        }
        assert!(
            shared > cells.len() / 2,
            "{shared} of {} cells share",
            cells.len()
        );
    }

    #[test]
    fn a_drawn_trunk_is_added_beside_a_trees_own_cylinders_and_mesh() {
        let cyl = |x: f32, z: f32, r: f32, h: f32| pyreal_physics::geom::CylSphere {
            low_pt: Vec3::new(x, 0.0, z),
            radius: r,
            height: h,
        };
        // A trunk leaning east as it rises, and narrowing.
        let trunk = DrawnTrunk {
            bands: [
                (0.0, 0.0, 0.5),
                (0.2, 0.0, 0.45),
                (0.4, 0.0, 0.42),
                (0.6, 0.0, 0.4),
            ],
        };
        let own = vec![cyl(0.0, -3.8, 0.3, 44.4), cyl(0.3, 0.0, 0.2, 2.0)];
        let tree = SetupGeometry {
            cyl_spheres: own.clone(),
            ..Default::default()
        };
        let g =
            with_drawn_trunk(&tree, trunk).expect("a tree with cylinders takes the drawn trunk");
        assert_eq!(g.cyl_spheres, own, "retail's cylinders stay");
        assert_eq!(g.added_cyl_spheres.len(), 4);
        let (first, top) = (g.added_cyl_spheres[0], g.added_cyl_spheres[3]);
        assert_eq!(
            (first.low_pt.z, first.radius),
            (-3.8, 0.5),
            "the lowest reaches retail's foot"
        );
        assert!((first.height - 4.4).abs() < 1e-4);
        assert_eq!(
            (top.low_pt.x, top.low_pt.z, top.radius),
            (0.6, 1.8, 0.4),
            "the highest follows the lean"
        );
        assert!(
            (top.low_pt.z + top.height - 40.6).abs() < 1e-3,
            "and reaches retail's top"
        );
        let meshed = SetupGeometry {
            has_physics_bsp: true,
            height: 12.0,
            ..Default::default()
        };
        let g = with_drawn_trunk(&meshed, trunk).expect("a tree with a physics mesh takes it too");
        assert!(
            g.has_physics_bsp && g.cyl_spheres.is_empty(),
            "its mesh stays"
        );
        assert_eq!(g.added_cyl_spheres[0].low_pt.z, 0.0);
        let top = g.added_cyl_spheres[3];
        assert!((top.low_pt.z + top.height - 12.0).abs() < 1e-4);
        assert!(
            with_drawn_trunk(&SetupGeometry::default(), trunk).is_none(),
            "nothing to collide with stays so"
        );
        let wide = |r: f32| SetupGeometry {
            cyl_spheres: vec![cyl(0.0, -3.8, r, 44.4)],
            ..Default::default()
        };
        assert!(
            with_drawn_trunk(&wide(1.53), trunk).is_none(),
            "a trunk inside retail's cylinder adds nothing"
        );
        let g = with_drawn_trunk(&wide(0.9), trunk).expect("the top band leans out");
        assert_eq!(g.added_cyl_spheres.len(), 1);
        assert_eq!(g.added_cyl_spheres[0].low_pt.x, 0.6);
    }

    /// Walks a two-sphere body (0 to 1.9 m, 0.5 m round) `step` a frame for ten seconds from
    /// `(x, y)` past a static `tree` standing at block-local (101, 100) on flat ground, and answers
    /// its path.
    fn walk(tree: SetupGeometry, (x, y): (f32, f32), step: Vec3) -> Vec<Vec3> {
        use pyreal_physics::{ScriptedMotion, StaticLandSource};
        use pyreal_primitives::{LandblockId, LocalTime, Quat};
        let mut land = StaticLandSource::linear();
        land.add_flat_block(LandblockId::new(0xA9, 0xB4), 10);
        let mut w = PhysicsWorld::new(Arc::new(land));
        let ground = 20.0;
        let place = |w: &mut PhysicsWorld, h: PhysHandle, at: Vec3| {
            let mut cell = LandblockId(0xA9B4).cell(1);
            let mut local = at;
            assert!(pyreal_physics::landdefs::adjust_to_outside(
                &mut cell, &mut local
            ));
            w.enter_cell(h, cell);
            let o = w.get_mut(h).expect("live");
            o.set_frame(Frame::new(at, Quat::IDENTITY));
            o.position = Position::new(cell, Frame::new(at, Quat::IDENTITY));
        };
        let t = w.create(ObjectId(0), Arc::new(tree), false);
        place(&mut w, t, Vec3::new(101.0, 100.0, ground));
        w.calc_cross_cells_static(t);
        let body = Arc::new(SetupGeometry {
            spheres: vec![
                Sphere::new(Vec3::new(0.0, 0.0, 0.5), 0.5),
                Sphere::new(Vec3::new(0.0, 0.0, 1.4), 0.5),
            ],
            sorting_sphere: Sphere::new(Vec3::new(0.0, 0.0, 1.0), 1.2),
            step_up_height: 0.3,
            step_down_height: 0.3,
            radius: 0.5,
            height: 1.9,
            ..SetupGeometry::default()
        });
        let b = w.create(ObjectId(1), body, true);
        place(&mut w, b, Vec3::new(x, y, ground));
        {
            let o = w.get_mut(b).expect("live");
            // The player's body, which meets the drawn trunks.
            o.meets_drawn_shapes = true;
            o.set_motion(Box::new(ScriptedMotion::new(
                vec![Frame::new(step, Quat::IDENTITY); 300],
                true,
            )));
            o.transient_state.set_active_bit(true);
            o.calc_acceleration();
            o.update_time = 0.0;
        }
        w.calc_cross_cells(b, false);
        let mut now = 0.0;
        let mut path = Vec::new();
        for _ in 0..300 {
            now += 1.0 / 30.0;
            w.use_time(LocalTime(now), false);
            path.push(w.get(b).expect("live").position.frame.origin);
        }
        path
    }

    /// How close `path` came to the side of a cylinder `c` of the tree at (101, 100) that reaches
    /// the body's height; negative is how far into it.
    fn closest(path: &[Vec3], c: pyreal_physics::geom::CylSphere) -> f32 {
        if c.low_pt.z > 1.9 {
            return f32::INFINITY;
        }
        path.iter()
            .map(|p| {
                let (dx, dy) = (p.x - 101.0 - c.low_pt.x, p.y - 100.0 - c.low_pt.y);
                (dx * dx + dy * dy).sqrt() - c.radius - 0.5
            })
            .fold(f32::INFINITY, f32::min)
    }

    // Oracle: the retail portal dat's setup 0x0200071F (leaning dead pine), one cylinder 2.092 m
    // round at its origin, and its trunk as base pack 0.4.53 draws it (`pack::drawn_trunks`).
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_leaning_pine_blocks_at_retails_cylinder_and_along_its_drawn_trunk() {
        use pyreal_primitives::num::math;
        let store = pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        });
        let mut stats = crate::setup::SetupPartStats::default();
        let pine = static_geometry(&store, DataId(0x0200_071F), &mut stats).expect("the pine");
        let own = pine.cyl_spheres[0];
        assert!(!pine.caches_physics_bsp() && pine.cyl_spheres.len() == 1);
        assert!((own.radius - 2.092).abs() < 1e-3);
        let drawn = DrawnTrunk {
            bands: [
                (0.659, -0.133, 0.887),
                (0.108, -0.052, 0.739),
                (-0.330, 0.211, 0.875),
                (0.951, -0.031, 0.648),
            ],
        };
        // Pack 0.4.53's trunk is inside retail's cylinder, so nothing is added: the pine is
        // retail's alone.
        assert!(with_drawn_trunk(&pine, drawn).is_none());
        // That trunk in place of retail's, as before, let a glancing body 0.3 m into retail's
        // cylinder, where the server, which keeps retail's, refuses it.
        let mut thin = pine.clone();
        thin.cyl_spheres[0].radius = 0.0;
        let mut instead = with_drawn_trunk(&thin, drawn).expect("bands");
        instead.cyl_spheres = std::mem::take(&mut instead.added_cyl_spheres);
        let path = walk(instead, (107.0, 100.4), Vec3::new(-0.1, 0.0, 0.0));
        assert!(closest(&path, own) < -0.3);

        // Drawn leaning 2.6 m east at chest height, past retail's cylinder: the body walking in
        // from the east stops at the drawn trunk, and from the west at retail's cylinder.
        let mut leaning = drawn;
        leaning.bands[2] = (2.6, 0.0, 0.5);
        let union = with_drawn_trunk(&pine, leaning).expect("the pine takes its trunk");
        assert_eq!(union.cyl_spheres, vec![own], "retail's stays");
        assert_eq!(
            union.added_cyl_spheres.len(),
            1,
            "only the band outside it is added"
        );
        let lean = union.added_cyl_spheres[0];
        assert_eq!((lean.low_pt.x, lean.low_pt.z), (2.6, 1.2));
        let east = walk(union.clone(), (107.0, 100.0), Vec3::new(-0.1, 0.0, 0.0));
        assert!(closest(&east, lean) > -0.01 && closest(&east, lean) < 0.05);
        let stop = east.last().expect("a path").x;
        assert!(
            (stop - (101.0 + 2.6 + 0.5 + 0.5)).abs() < 0.05,
            "stopped at {stop}"
        );
        let alone = walk(pine, (107.0, 100.0), Vec3::new(-0.1, 0.0, 0.0));
        assert!(
            closest(&alone, lean) < -0.3,
            "retail's alone lets the body under the lean"
        );
        let west = walk(union.clone(), (95.0, 100.0), Vec3::new(0.1, 0.0, 0.0));
        assert!(closest(&west, own) > -0.01 && closest(&west, own) < 0.05);

        // Into the crease where the two meet, (103.4, 100.98), head on and a little either way:
        // the body stays there, in neither, wobbling a few centimetres as it does in any crease
        // between two of retail's cylinders.
        let mut crease = Vec::new();
        for k in 0..3 {
            #[allow(clippy::cast_precision_loss)]
            let a = std::f32::consts::FRAC_PI_4 + (k - 1) as f32 * 0.01;
            let path = walk(
                union.clone(),
                (105.4, 102.98),
                Vec3::new(-0.1 * math::cosf(a), -0.1 * math::sinf(a), 0.0),
            );
            assert!(closest(&path, own) > -0.01 && closest(&path, lean) > -0.01);
            crease.extend_from_slice(&path[path.len() - 30..]);
        }
        assert!(
            crease
                .iter()
                .all(|p| (p.x - 103.42).abs() < 0.05 && (p.y - 101.01).abs() < 0.05),
            "{crease:?}"
        );
    }

    /// Where a 0.3 m eye swept from `from` to `to` ends past a static `thing` at block-local
    /// (101, 100) on flat ground (z 20), by the camera's sweep or by the plain one.
    fn eye_past(thing: SetupGeometry, from: Vec3, to: Vec3, camera: bool) -> Vec3 {
        use pyreal_physics::StaticLandSource;
        use pyreal_primitives::{LandblockId, Quat};
        let mut land = StaticLandSource::linear();
        land.add_flat_block(LandblockId::new(0xA9, 0xB4), 10);
        let mut w = PhysicsWorld::new(Arc::new(land));
        let cell_of = |at: Vec3| {
            let mut cell = LandblockId(0xA9B4).cell(1);
            let mut local = at;
            assert!(pyreal_physics::landdefs::adjust_to_outside(
                &mut cell, &mut local
            ));
            cell
        };
        let at = Vec3::new(101.0, 100.0, 20.0);
        let t = w.create(ObjectId(0), Arc::new(thing), false);
        w.enter_cell(t, cell_of(at));
        if let Some(o) = w.get_mut(t) {
            o.set_frame(Frame::new(at, Quat::IDENTITY));
            o.position = Position::new(cell_of(at), Frame::new(at, Quat::IDENTITY));
        }
        w.calc_cross_cells_static(t);
        let me = w.create(ObjectId(1), Arc::new(SetupGeometry::default()), true);
        if let Some(o) = w.get_mut(me) {
            o.meets_drawn_shapes = true;
        }
        let cell = cell_of(from);
        w.enter_cell(me, cell);
        let (a, b) = (
            Position::new(cell, Frame::new(from, Quat::IDENTITY)),
            Position::new(cell, Frame::new(to, Quat::IDENTITY)),
        );
        let sphere = Sphere::new(Vec3::ZERO, pyreal_physics::globals::VIEWER_SPHERE_RADIUS);
        let state = pyreal_physics::globals::VIEWER_OBJECT_INFO_STATE;
        let swept = if camera {
            w.sweep_camera(me, state, sphere, cell, &a, &b)
        } else {
            w.sweep_sphere(me, state, sphere, cell, &a, &b)
        };
        swept
            .expect("the sweep runs")
            .sphere_path
            .curr_pos
            .frame
            .origin
    }

    // Oracle: the retail portal dat's setup 0x02000B3A (giant mushroom): one stem cylinder
    // 0.619 m round, and a cap drawn 4.76 to 7.36 m up and up to 3.97 m out with no collision. The
    // pack's stem (0.4.x-0.5.7, trees/0x02000B3A) is 0.92 m round at its foot.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn a_giant_mushrooms_cap_stops_the_camera_and_bodies_walk_as_in_retail() {
        let store = pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        });
        let id = DataId(0x0200_0B3A);
        let mut stats = crate::setup::SetupPartStats::default();
        let retail = static_geometry(&store, id, &mut stats).expect("the mushroom");
        let g =
            (*load_static_geometry(&store, id, true, &mut stats).expect("the mushroom")).clone();
        // Bodies meet retail's stem alone, though the pack draws it wider (0.92 m at its foot).
        assert_eq!(g.cyl_spheres, retail.cyl_spheres);
        let wide = DrawnTrunk {
            bands: [
                (0.0, 0.0, 0.92),
                (0.0, 0.0, 0.81),
                (0.0, 0.0, 0.75),
                (0.0, 0.0, 0.68),
            ],
        };
        assert!(
            with_drawn_trunk(&retail, wide).is_some(),
            "it would add bands"
        );
        let drawn = with_drawn_shapes(retail.clone(), Some(wide), g.camera_cyl_spheres.clone());
        assert!(drawn.added_cyl_spheres.is_empty() && drawn.cyl_spheres == retail.cyl_spheres);
        assert!((g.cyl_spheres[0].radius - 0.619).abs() < 1e-3);
        assert!(g.added_cyl_spheres.is_empty() && retail.camera_cyl_spheres.is_empty());
        // The camera meets the cap, cut into bands from its rim to its top.
        let caps = &g.camera_cyl_spheres;
        assert!(
            (2..=crate::camera_caps::MAX_BANDS).contains(&caps.len()),
            "{caps:?}"
        );
        let bottom = caps
            .iter()
            .map(|c| c.low_pt.z)
            .fold(f32::INFINITY, f32::min);
        let top = caps
            .iter()
            .map(|c| c.low_pt.z + c.height)
            .fold(0.0, f32::max);
        let widest = caps.iter().map(|c| c.radius).fold(0.0, f32::max);
        assert!(
            (bottom - 4.76).abs() < 0.05 && (top - 7.36).abs() < 0.05,
            "{caps:?}"
        );
        assert!(widest > 3.6 && widest < 4.0, "{caps:?}");

        // A camera pulled up past the stem from a pivot 1.5 m over a player 2 m from it stops
        // under the cap; a line of sight goes on through it.
        let (from, to) = (Vec3::new(103.0, 101.5, 21.5), Vec3::new(100.0, 101.5, 27.0));
        let cam = eye_past(g.clone(), from, to, true);
        assert!(
            cam.z < 20.0 + 4.76 - 0.29 && cam.z > 20.0 + 4.76 - 0.5,
            "the camera stops under the cap: {cam:?}"
        );
        let sight = eye_past(g.clone(), from, to, false);
        assert!(sight.z > 26.95, "a line of sight passes: {sight:?}");
        let old = eye_past(retail.clone(), from, to, true);
        assert!(
            old.z > 26.95,
            "with retail's shapes the camera went in: {old:?}"
        );

        // A body walks under the cap and round the stem exactly as with retail's shapes.
        let path = walk(g, (106.0, 100.4), Vec3::new(-0.1, 0.0, 0.0));
        assert_eq!(
            path,
            walk(retail, (106.0, 100.4), Vec3::new(-0.1, 0.0, 0.0))
        );
        assert!(path.iter().any(|p| (p.x - 101.0).abs() < 1.0));
        assert!(path.last().expect("a path").x < 96.0, "it walked on");
    }

    // Oracle: `client_cell_1.dat`, through the environment-cell and environment decoders (whose
    // own tests consume all 805,347 cell records' payloads exactly) and the cell geometry.
    // What this adds is the claim the *wiring* makes: that the ids this file computes address the
    // records the client addresses, and that the three polarity details above are right.
    //
    // The decoded Holtburg (0xA9B4) cell data names cell `0xA9B40100`
    // and its portal to `0xA9B40110`.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn holtburgs_interior_cells_load_and_their_portals_point_at_each_other() {
        // Absent dats fail rather than skip: a checkout with no retail dats would otherwise
        // report `... ok` having loaded no cell.
        let store = pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        });
        let mut loader = EnvCellLoader::new();
        let cells = loader.load_block(&store, 0xA9B4);
        assert!(
            !cells.is_empty(),
            "Holtburg has buildings, so it has interior cells"
        );
        assert_eq!(
            loader.stats.undecodable, 0,
            "an environment cell would not decode"
        );
        assert_eq!(
            loader.stats.missing, 0,
            "num_cells named an id the dat does not carry"
        );
        assert_eq!(
            loader.stats.no_environment, 0,
            "a cell's environment record is missing"
        );
        assert_eq!(loader.stats.loaded, cells.len() as u64);

        // The ids are contiguous from 0xA9B40100.
        for (i, c) in cells.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation)]
            let want = 0xA9B4_0000 | (FIRST_ENV_CELL + i as u32);
            assert_eq!(c.id.0, want, "cell {i}");
        }

        let geom: Vec<EnvCellGeometry> = cells.iter().map(physics_geometry).collect();
        // Every cell has a volume and something solid in it, or there is nothing to stand in and
        // nothing to collide with.
        assert!(
            geom.iter().all(|g| g.cell_bsp.is_some()),
            "a cell has no cell BSP"
        );
        assert!(
            geom.iter().all(|g| g.physics_bsp.is_some()),
            "a cell has no physics BSP"
        );
        assert!(
            geom.iter().all(|g| !g.physics_polygons.is_empty()),
            "a cell has no physics polygons"
        );

        // Portals are symmetric: whatever a cell names as its neighbour must name it back. This is
        // what catches the landblock base being left off the id, which would otherwise produce a
        // self-consistent-looking `0x0110`.
        let ids: std::collections::BTreeSet<u32> = geom.iter().map(|g| g.id.0).collect();
        let mut interior = 0usize;
        let mut outside = 0usize;
        for g in &geom {
            for p in &g.portals {
                if p.other_cell_id == 0xFFFF_FFFF {
                    outside += 1;
                    continue;
                }
                interior += 1;
                assert!(
                    ids.contains(&p.other_cell_id),
                    "{:#010X} opens onto {:#010X}, which is not a cell of this block",
                    g.id.0,
                    p.other_cell_id
                );
                let other = geom
                    .iter()
                    .find(|o| o.id.0 == p.other_cell_id)
                    .expect("just checked");
                assert!(
                    other.portals.iter().any(|q| q.other_cell_id == g.id.0),
                    "{:#010X} -> {:#010X} is one-way",
                    g.id.0,
                    p.other_cell_id
                );
                // Two cells sharing a doorway sit on opposite sides of its plane.
                let back = other
                    .portals
                    .iter()
                    .find(|q| q.other_cell_id == g.id.0)
                    .expect("just checked");
                assert_ne!(
                    p.portal_side, back.portal_side,
                    "{:#010X} and {:#010X} claim the same side of their shared portal",
                    g.id.0, p.other_cell_id
                );
            }
        }
        assert!(interior > 0, "no cell connects to another");
        assert!(
            outside > 0,
            "no cell opens to the outdoors, so nobody could walk in"
        );
    }

    /// The cells each of Holtburg's room statics is registered in, every cell a static's
    /// geometry reaches, as a map from `(cell, index among the cell's statics)`.
    fn holtburg_registrations(
        store: &Arc<RetailDatStore>,
        source: &dyn pyreal_physics::LandSource,
        decoded: &[DecodedCell],
    ) -> BTreeMap<(u32, usize), Vec<(u32, bool)>> {
        let mut stats = crate::setup::SetupPartStats::default();
        let mut out = BTreeMap::new();
        for d in decoded {
            for (i, s) in cell_statics(d).iter().enumerate() {
                let g = static_geometry(store, s.id, &mut stats).expect("every static decodes");
                let cells = static_cross_cells(source, &g, s)
                    .into_iter()
                    .map(|(c, present)| (c.0, present))
                    .collect();
                out.insert((d.id.0, i), cells);
            }
        }
        out
    }

    // Oracle: `client_cell_1.dat` and `client_portal.dat`, decoded independently by the
    // physics land source (`DatLandSource`) over Holtburg and its eight neighbours, which is
    // the residency a viewer in Holtburg has. The census over the whole cell dat (593,927
    // statics) found the block's own land and cells enough for every static in it.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn holtburgs_room_statics_are_registered_in_the_rooms_and_land_cells_their_boxes_reach() {
        let store = Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        }));
        let region = crate::landblock::load_region(&store).expect("the region decodes");
        let holtburg = pyreal_primitives::LandblockId(0xA9B4);
        let decoded = EnvCellLoader::new().load_block(&store, holtburg.0);
        let lbi_id = crate::landblock::lbi_did(holtburg.0);
        let lbi = pyreal_assets::world::LandblockInfo::decode_payload(
            lbi_id,
            &store
                .read_typed(DbType::Lbi, lbi_id)
                .expect("Holtburg's info"),
        )
        .expect("decodes");

        let resident = crate::land_source::DatLandSource::new(Arc::clone(&store), &region)
            .expect("the retail height table");
        for x in 0xA8..=0xAA_u16 {
            for y in 0xB3..=0xB5_u16 {
                resident.load_block_cells(pyreal_primitives::LandblockId((x << 8) | y));
            }
        }
        let table = *pyreal_physics::LandSource::height_table(&resident);
        let own = BlockCellSource::new(
            holtburg,
            pyreal_physics::LandSource::landblock(&resident, holtburg),
            &table,
            (&decoded, &lbi.buildings),
            &mut CellBspMemo::new(),
        );
        let world = holtburg_registrations(&store, &resident, &decoded);
        let block = holtburg_registrations(&store, &own, &decoded);
        assert_eq!(world.len(), 405, "Holtburg's rooms hold 405 statics");
        assert_eq!(
            block, world,
            "the block's own cells register every static where the resident world does"
        );

        let elsewhere: BTreeMap<(u32, usize), Vec<u32>> = world
            .iter()
            .map(|(k, cells)| {
                assert_eq!(
                    cells[0],
                    (k.0, true),
                    "a static is registered in its own cell first"
                );
                assert!(
                    cells.iter().all(|(_, present)| *present),
                    "every cell a Holtburg static reaches is resident"
                );
                (*k, cells[1..].iter().map(|(c, _)| *c).collect())
            })
            .filter(|(_, v): &(_, Vec<u32>)| !v.is_empty())
            .collect();
        assert_eq!(
            elsewhere.len(),
            34,
            "34 of them reach another cell: {elsewhere:X?}"
        );
        let outdoors: BTreeMap<(u32, usize), Vec<u32>> = elsewhere
            .iter()
            .map(|(k, v)| {
                (
                    *k,
                    v.iter()
                        .copied()
                        .filter(|c| c & 0xFFFF < FIRST_ENV_CELL)
                        .collect::<Vec<u32>>(),
                )
            })
            .filter(|(_, v)| !v.is_empty())
            .collect();
        // One building's piece in its first room reaches through the room's door into the land
        // cell outside, and so does a small piece by another building's doorway.
        assert_eq!(
            outdoors,
            BTreeMap::from([
                ((0xA9B4_0100, 0), vec![0xA9B4_001E]),
                ((0xA9B4_0129, 1), vec![0xA9B4_0016]),
            ]),
            "two of Holtburg's room statics cross an outdoor portal"
        );
        // A static without a physics mesh or cylinder spheres is registered by its parts'
        // boxes, not by its sorting sphere as a moving object would be: this one's box reaches
        // the next room and its sphere does not.
        assert_eq!(
            elsewhere.get(&(0xA9B4_0101, 2)),
            Some(&vec![0xA9B4_010F]),
            "the box-registered piece by the inner doorway"
        );
        let piece = cell_statics(
            decoded
                .iter()
                .find(|d| d.id.0 == 0xA9B4_0101)
                .expect("the room"),
        )[2];
        let g = static_geometry(
            &store,
            piece.id,
            &mut crate::setup::SetupPartStats::default(),
        )
        .expect("decodes");
        assert!(!g.caches_physics_bsp() && g.cyl_spheres.is_empty());
        let mut by_sphere = pyreal_physics::cell::CellArray::new();
        let mut interior = false;
        let sphere = Sphere::new(
            pyreal_physics::math::localtoglobal(&piece.frame, g.sorting_sphere.center),
            g.sorting_sphere.radius,
        );
        pyreal_physics::cell::CellResolver::new(&resident).find_cell_list(
            &Position::new(piece.cell, piece.frame),
            &[sphere],
            &mut by_sphere,
            false,
            &mut interior,
        );
        assert_eq!(
            by_sphere
                .cells
                .iter()
                .map(|c| c.cell_id.0)
                .collect::<Vec<_>>(),
            vec![0xA9B4_0101],
            "its sorting sphere stays in its own room"
        );
    }

    /// Which of the static rule's arms places a static, decided from its geometry alone.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum StaticArm {
        /// A part carries a physics mesh: the parts' boxes.
        Mesh,
        /// No physics mesh, but cylinder spheres: those spheres.
        Cylinders,
        /// Neither: the parts' boxes, where a moving object takes its sorting sphere.
        Boxes,
    }

    /// The static rule, written out here from its two arms rather than through
    /// `find_static_cell_list`, so that a mistake in that function's arm choice or sphere
    /// placement shows as a difference. The cell searches it hands to are the physics crate's own.
    fn static_rule_by_hand(
        land: &dyn pyreal_physics::LandSource,
        g: &SetupGeometry,
        s: &CellStatic,
    ) -> (StaticArm, Vec<(u32, bool)>) {
        let pos = Position::new(s.cell, s.frame);
        let resolver = pyreal_physics::cell::CellResolver::new(land);
        let mut arr = pyreal_physics::cell::CellArray::new();
        arr.do_not_load_cells = true;
        let arm = if g.caches_physics_bsp() {
            StaticArm::Mesh
        } else if g.cyl_spheres.is_empty() {
            StaticArm::Boxes
        } else {
            StaticArm::Cylinders
        };
        if arm == StaticArm::Cylinders {
            // Each cylinder's low point, placed, with its radius, both as the setup has them;
            // at most ten.
            let spheres: Vec<Sphere> = g
                .cyl_spheres
                .iter()
                .take(10)
                .map(|c| {
                    Sphere::new(
                        pyreal_physics::math::localtoglobal(&s.frame, c.low_pt),
                        c.radius,
                    )
                })
                .collect();
            let mut interior = false;
            resolver.find_cell_list(&pos, &spheres, &mut arr, false, &mut interior);
        } else {
            // The parts at their setup-sized offsets: a static is registered before it is scaled.
            let parts: Vec<pyreal_physics::source::PhysicsPart> = (0..g.parts.len())
                .filter_map(|i| g.placed_part(i, &pos, 1.0))
                .collect();
            resolver.find_bbox_cell_list(&pos, &parts, &mut arr);
        }
        (
            arm,
            arr.cells
                .iter()
                .map(|c| (c.cell_id.0, c.cell.is_some()))
                .collect(),
        )
    }

    // Oracle: `client_cell_1.dat` and `client_portal.dat` through the physics land source over
    // Holtburg and its eight neighbours, the residency a body in Holtburg has. The cells each
    // body should be in come from the static rule written out in the test
    // (`static_rule_by_hand`), and the per-arm counts and the two named pieces are fixed numbers
    // read off the retail data; the moving rule is the physics world's own `calc_cross_cells`.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn holtburgs_room_static_bodies_are_registered_in_the_cells_the_static_rule_reaches() {
        use pyreal_physics::V3;
        let store = Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
            panic!(
                "the retail dats are this test's oracle and they are not under {} -- \
                 set PYREAL_TEST_DAT_DIR",
                pyreal_dat::testing::dat_dir().display()
            )
        }));
        let region = crate::landblock::load_region(&store).expect("the region decodes");
        let resident = Arc::new(
            crate::land_source::DatLandSource::new(Arc::clone(&store), &region)
                .expect("the retail height table"),
        );
        for x in 0xA8..=0xAA_u16 {
            for y in 0xB3..=0xB5_u16 {
                resident.load_block_cells(pyreal_primitives::LandblockId((x << 8) | y));
            }
        }
        let decoded = EnvCellLoader::new().load_block(&store, 0xA9B4);
        let mut world =
            PhysicsWorld::new(Arc::clone(&resident) as Arc<dyn pyreal_physics::LandSource>);
        let mut statics = CellStaticObjects::new();
        let mut bodies: BTreeMap<(u32, usize), PhysHandle> = BTreeMap::new();
        let mut placements: BTreeMap<(u32, usize), CellStatic> = BTreeMap::new();
        for d in &decoded {
            let st = cell_statics(d);
            let made = statics.init(&store, &mut world, &st);
            for (i, h) in made.into_iter().enumerate() {
                if let Some(h) = h {
                    bodies.insert((d.id.0, i), h);
                    placements.insert((d.id.0, i), st[i]);
                }
            }
        }
        assert_eq!(
            bodies.len(),
            405,
            "every one of Holtburg's 405 room statics has a body"
        );
        let registered_in = |world: &PhysicsWorld, h: PhysHandle| -> Vec<(u32, bool)> {
            world
                .get(h)
                .expect("a live body")
                .shadow_objects
                .iter()
                .map(|s| (s.cell_id.0, s.cell_present))
                .collect()
        };

        // Each body is registered in exactly the cells the rule written out above gives, and the
        // pieces each arm places, and how many of them reach another cell, are fixed.
        let mut stats = crate::setup::SetupPartStats::default();
        let mut per_arm: BTreeMap<StaticArm, (usize, usize)> = BTreeMap::new();
        for (k, h) in &bodies {
            let s = &placements[k];
            let g = static_geometry(&store, s.id, &mut stats).expect("every static decodes");
            let (arm, want) = static_rule_by_hand(&*resident, &g, s);
            let got = registered_in(&world, *h);
            assert_eq!(
                got, want,
                "the body of {:#010X} #{} is registered where the static rule's {arm:?} arm puts it",
                k.0, k.1
            );
            let e = per_arm.entry(arm).or_default();
            e.0 += 1;
            e.1 += usize::from(got.len() > 1);
        }
        assert_eq!(
            per_arm,
            BTreeMap::from([
                (StaticArm::Mesh, (209, 26)),
                (StaticArm::Cylinders, (24, 1)),
                (StaticArm::Boxes, (172, 7)),
            ]),
            "Holtburg's room statics by arm: (pieces, pieces registered beyond their own cell)"
        );

        // The two pieces of Holtburg the moving rule places otherwise. Neither has a physics mesh
        // or cylinder spheres; each is registered in the next room, which its box reaches and its
        // sorting sphere does not. Neither can be touched from there: one has no collision
        // spheres at all, and the other's sphere stays in its own room.
        for (piece, next, spheres) in [
            ((0xA9B4_0101, 2), 0xA9B4_010F, 1),
            ((0xA9B4_0156, 0), 0xA9B4_0157, 0),
        ] {
            let s = &placements[&piece];
            let g = static_geometry(&store, s.id, &mut stats).expect("decodes");
            assert!(!g.caches_physics_bsp() && g.cyl_spheres.is_empty());
            assert_eq!(
                g.spheres.len(),
                spheres,
                "{:#010X} #{}'s spheres",
                piece.0,
                piece.1
            );
            let placed: Vec<Sphere> = g
                .spheres
                .iter()
                .map(|c| {
                    Sphere::new(
                        pyreal_physics::math::localtoglobal(&s.frame, c.center.mul(s.scale)),
                        c.radius * s.scale,
                    )
                })
                .collect();
            if !placed.is_empty() {
                let mut by_spheres = pyreal_physics::cell::CellArray::new();
                let mut interior = false;
                pyreal_physics::cell::CellResolver::new(&*resident).find_cell_list(
                    &Position::new(s.cell, s.frame),
                    &placed,
                    &mut by_spheres,
                    false,
                    &mut interior,
                );
                assert_eq!(
                    by_spheres
                        .cells
                        .iter()
                        .map(|c| c.cell_id.0)
                        .collect::<Vec<_>>(),
                    vec![piece.0],
                    "{:#010X} #{}'s collision sphere stays in its own room",
                    piece.0,
                    piece.1
                );
            }
            let h = bodies[&piece];
            assert_eq!(
                registered_in(&world, h),
                vec![(piece.0, true), (next, true)],
                "{:#010X} #{} is registered in its own room and the one its box reaches",
                piece.0,
                piece.1
            );
            world.calc_cross_cells(h, true);
            assert_eq!(
                registered_in(&world, h),
                vec![(piece.0, true)],
                "the moving rule leaves {:#010X} #{} in its own room only",
                piece.0,
                piece.1
            );
            world.calc_cross_cells_static(h);
        }
    }
}
