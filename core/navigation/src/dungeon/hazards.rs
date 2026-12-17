//! The lava and acid floors RynthAi's dungeon patrol keeps out of, ported from its
//! `DungeonHazardSurfaces`, the floor rule of `DungeonLOS.GetCellFloorSurfaces`, the hazard part
//! of `DungeonPathfinder` and the hazard cells of `WorldObjectCache`. A cell is a hazard when a
//! picture the player listed in `HazardTextures.txt` is on its walkable floor, when a pool was
//! sighted in it, when the character was hurt in it, or when the player marked it by hand. A
//! floor is a drawn polygon that is no portal and faces up at least as steeply as the game's
//! `FloorZ` once the cell is turned as it lies in the world, so a picture on walls or ceilings
//! never marks a cell. Everything here is pure. The files the hazards are kept in are read and
//! written by the plugin host through [`HazardStore`] and the texture list's own reader.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pyreal_physics::{DrawnPolygon, DungeonCell};
use pyreal_primitives::{Quat, Vec3};

use super::graph::{is_drop_edge, Graph};
use super::options::DungeonPatrolOptions;
use crate::NavSource;

/// The steepest a floor a body stands on may be, as the up part of its unit normal
/// (`DungeonLOS.FloorZ`, the game's `PhysicsGlobals.FloorZ`, about 48 degrees).
pub const FLOOR_Z: f32 = 0.66417;

/// The share of a landblock's floored cells a picture may be on and still be learned
/// (`LearnFromCell`'s `rareFractionMax`).
pub const RARE_FRACTION_MAX: f64 = 0.25;

/// Whether a polygon, its vertices in winding order, faces up at least as steeply as
/// [`FLOOR_Z`] (`IsWalkableFloor`). Its Newell normal counts counter-clockwise seen from above as
/// up. Walls, ceilings and slopes too steep to stand on are no floor, and nor is a polygon of
/// fewer than three points or of points in a line.
#[must_use]
pub fn is_walkable_floor(v: &[Vec3]) -> bool {
    if v.len() < 3 {
        return false;
    }
    let (mut nx, mut ny, mut nz) = (0.0f64, 0.0f64, 0.0f64);
    let n = v.len();
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        let (ax, ay, az) = (f64::from(a.x), f64::from(a.y), f64::from(a.z));
        let (bx, by, bz) = (f64::from(b.x), f64::from(b.y), f64::from(b.z));
        nx += (ay - by) * (az + bz);
        ny += (az - bz) * (ax + bx);
        nz += (ax - bx) * (ay + by);
    }
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    len > 1e-9 && nz / len >= f64::from(FLOOR_Z)
}

/// The surfaces shown on walkable floor among `polys` (`FloorSurfaceIds`). These are the
/// surfaces of the polygons that are no portal, have a front surface, and are
/// [`is_walkable_floor`], each once, in the order first seen. The polygons carry their surface
/// already looked up in the cell's list, `None` for none or for an index past the list's end.
#[must_use]
pub fn floor_surface_ids(polys: &[DrawnPolygon]) -> Vec<u32> {
    let mut result = Vec::new();
    for p in polys {
        let Some(s) = p.surface else { continue };
        if p.portal || !is_walkable_floor(&p.vertices) {
            continue;
        }
        if !result.contains(&s) {
            result.push(s);
        }
    }
    result
}

/// `v` turned by `q` in single precision, as the original turns a cell's vertices
/// (`DungeonLOS.RotateByQuat`).
fn rotate_by_quat(v: Vec3, q: Quat) -> Vec3 {
    let cx = q.y * v.z - q.z * v.y;
    let cy = q.z * v.x - q.x * v.z;
    let cz = q.x * v.y - q.y * v.x;
    let cx2 = q.y * cz - q.z * cy;
    let cy2 = q.z * cx - q.x * cz;
    let cz2 = q.x * cy - q.y * cx;
    Vec3::new(
        v.x + 2.0 * (q.w * cx + cx2),
        v.y + 2.0 * (q.w * cy + cy2),
        v.z + 2.0 * (q.w * cz + cz2),
    )
}

/// For each cell of a landblock, the surfaces (`0x08……`) its walkable floor shows
/// (`GetCellFloorSurfaces`). Each cell's drawn polygons are first turned as the cell lies in the
/// world. Only its turn counts, so the cell's position is left out. Cells with no floor, such as
/// a cap holding only a ceiling, are absent.
#[must_use]
pub fn get_cell_floor_surfaces(cells: &[DungeonCell]) -> BTreeMap<u32, Vec<u32>> {
    let mut result = BTreeMap::new();
    for c in cells {
        let polys: Vec<DrawnPolygon> = c
            .drawn
            .iter()
            .map(|p| DrawnPolygon {
                vertices: p
                    .vertices
                    .iter()
                    .map(|&v| rotate_by_quat(v, c.frame.rotation))
                    .collect(),
                portal: p.portal,
                surface: p.surface,
            })
            .collect();
        let floor = floor_surface_ids(&polys);
        if !floor.is_empty() {
            result.insert(c.id.0, floor);
        }
    }
    result
}

/// The pictures on `cell`'s floor that are on the floor of at most `rare_fraction_max` of the
/// landblock's floored cells, in id order (`RareFloorTextures`). A picture that only lava or acid
/// cells use is rare, and the dungeon's common floors are not.
#[must_use]
pub fn rare_floor_textures(
    cell: u32,
    floor_tex_by_cell: &BTreeMap<u32, BTreeSet<u32>>,
    rare_fraction_max: f64,
) -> Vec<u32> {
    let mut rare = Vec::new();
    let Some(here) = floor_tex_by_cell.get(&cell).filter(|h| !h.is_empty()) else {
        return rare;
    };
    let mut freq: BTreeMap<u32, u32> = BTreeMap::new();
    for texs in floor_tex_by_cell.values() {
        for &t in texs {
            *freq.entry(t).or_default() += 1;
        }
    }
    let Ok(total) = u32::try_from(floor_tex_by_cell.len()) else {
        return rare;
    };
    if total == 0 {
        return rare;
    }
    let total = f64::from(total);
    for &t in here {
        if f64::from(freq.get(&t).copied().unwrap_or(0)) / total <= rare_fraction_max {
            rare.push(t);
        }
    }
    rare.sort_unstable();
    rare
}

/// The hazard floor pictures and what they mark in a landblock (`DungeonHazardSurfaces`). The
/// pictures are the `0x05……` ids of `HazardTextures.txt`, given by the plugin host when it reads
/// the file. Whenever a call that changes the list answers so, the host writes the list back.
/// The floors read are kept for one landblock, the patrol's, and the cells marked are kept until
/// the list changes.
#[derive(Debug, Clone, Default)]
pub struct DungeonHazardSurfaces {
    textures: BTreeSet<u32>,
    /// Surface to picture, 0 for a surface of one colour or one not there. Surfaces are the same
    /// in every dungeon, so this is kept for good.
    surf_tex: BTreeMap<u32, u32>,
    /// The landblock whose marked cells are kept, and those cells.
    cached_cells: Option<(u16, BTreeSet<u32>)>,
    /// The landblock whose floor pictures are kept, and those pictures by cell.
    floor_tex: Option<(u16, BTreeMap<u32, BTreeSet<u32>>)>,
}

impl DungeonHazardSurfaces {
    /// The hazard pictures `textures`, as read from the list.
    #[must_use]
    pub fn new(textures: impl IntoIterator<Item = u32>) -> Self {
        Self {
            textures: textures.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Whether `orig_texture_id` is on the list (`IsHazardTexture`). Never 0.
    #[must_use]
    pub fn is_hazard_texture(&self, orig_texture_id: u32) -> bool {
        orig_texture_id != 0 && self.textures.contains(&orig_texture_id)
    }

    /// How many pictures are on the list (`HazardTextureCount`).
    #[must_use]
    pub fn hazard_texture_count(&self) -> usize {
        self.textures.len()
    }

    /// The list in id order (`ListHazardTextures`).
    #[must_use]
    pub fn list_hazard_textures(&self) -> Vec<u32> {
        self.textures.iter().copied().collect()
    }

    /// The list, for writing it back.
    #[must_use]
    pub const fn textures(&self) -> &BTreeSet<u32> {
        &self.textures
    }

    /// Put `orig_texture_id` on the list and forget the cells marked (`AddHazardTexture`). True
    /// when it is new, and then the host writes the list.
    pub fn add_hazard_texture(&mut self, orig_texture_id: u32) -> bool {
        if orig_texture_id == 0 || !self.textures.insert(orig_texture_id) {
            return false;
        }
        self.cached_cells = None;
        true
    }

    /// Take `orig_texture_id` off the list and forget the cells marked (`RemoveHazardTexture`).
    /// True when it was there, and then the host writes the list.
    pub fn remove_hazard_texture(&mut self, orig_texture_id: u32) -> bool {
        if !self.textures.remove(&orig_texture_id) {
            return false;
        }
        self.cached_cells = None;
        true
    }

    /// Take the list as read again after the player edited the file, and forget the cells
    /// marked (`Reload`).
    pub fn reload(&mut self, textures: impl IntoIterator<Item = u32>) {
        self.textures = textures.into_iter().collect();
        self.cached_cells = None;
    }

    /// Forget the cells marked, so the next ask works them out again (`InvalidateCells`).
    pub fn invalidate_cells(&mut self) {
        self.cached_cells = None;
    }

    /// The picture a surface (`0x08……`) is drawn with, 0 for a surface of one colour or one not
    /// there (`ResolveOrigTextureId`). Kept once read.
    pub fn resolve_orig_texture_id<S: NavSource + ?Sized>(&mut self, src: &S, surface: u32) -> u32 {
        if let Some(&t) = self.surf_tex.get(&surface) {
            return t;
        }
        let t = src.surface_texture(surface).unwrap_or(0);
        self.surf_tex.insert(surface, t);
        t
    }

    /// Each cell of `block` with a pictured floor, and the pictures on that floor
    /// (`GetFloorTextures`). Kept for the one landblock, unless nothing could be read.
    pub fn get_floor_textures<S: NavSource + ?Sized>(
        &mut self,
        block: u16,
        src: &S,
    ) -> BTreeMap<u32, BTreeSet<u32>> {
        if let Some((b, map)) = &self.floor_tex {
            if *b == block {
                return map.clone();
            }
        }
        let mut map = BTreeMap::new();
        for (cell, surfaces) in get_cell_floor_surfaces(&src.dungeon_cells(block)) {
            let set: BTreeSet<u32> = surfaces
                .iter()
                .map(|&s| self.resolve_orig_texture_id(src, s))
                .filter(|&t| t != 0)
                .collect();
            if !set.is_empty() {
                map.insert(cell, set);
            }
        }
        // Nothing read, the cells not there yet, is no answer to keep for this landblock.
        if !map.is_empty() {
            self.floor_tex = Some((block, map.clone()));
        }
        map
    }

    /// The pictures on one cell's floor, empty when none (`GetCellFloorTextures`).
    pub fn get_cell_floor_textures<S: NavSource + ?Sized>(
        &mut self,
        cell_id: u32,
        src: &S,
    ) -> BTreeSet<u32> {
        self.get_floor_textures(block_of(cell_id), src)
            .remove(&cell_id)
            .unwrap_or_default()
    }

    /// The cells of `block` whose walkable floor shows a picture on the list
    /// (`ComputeHazardCells`). Kept for the landblock once there is a real answer. An empty list
    /// is one, and floors not yet read are not.
    pub fn compute_hazard_cells<S: NavSource + ?Sized>(
        &mut self,
        block: u16,
        src: &S,
    ) -> BTreeSet<u32> {
        if let Some((b, cells)) = &self.cached_cells {
            if *b == block {
                return cells.clone();
            }
        }
        let (cells, settled) = if self.hazard_texture_count() == 0 {
            (BTreeSet::new(), true)
        } else {
            let floors = self.get_floor_textures(block, src);
            (self.hazard_cells_from(&floors), !floors.is_empty())
        };
        if settled {
            self.cached_cells = Some((block, cells.clone()));
        }
        cells
    }

    /// The cells whose floor pictures include one on the list (`HazardCellsFrom`).
    #[must_use]
    pub fn hazard_cells_from(
        &self,
        floor_tex_by_cell: &BTreeMap<u32, BTreeSet<u32>>,
    ) -> BTreeSet<u32> {
        floor_tex_by_cell
            .iter()
            .filter(|(_, texs)| texs.iter().any(|&t| self.is_hazard_texture(t)))
            .map(|(&c, _)| c)
            .collect()
    }

    /// Standing in a hazard cell, put on the list the pictures on its floor that are rare across
    /// the landblock's floors (`LearnFromCell`). The common floors are never taken, so the whole
    /// dungeon is never banned, and walls and ceilings are never looked at. Answers the pictures
    /// newly listed, and when there are any the host writes the list.
    pub fn learn_from_cell<S: NavSource + ?Sized>(
        &mut self,
        cell_id: u32,
        src: &S,
        rare_fraction_max: f64,
    ) -> Vec<u32> {
        let floors = self.get_floor_textures(block_of(cell_id), src);
        rare_floor_textures(cell_id, &floors, rare_fraction_max)
            .into_iter()
            .filter(|&t| self.add_hazard_texture(t))
            .collect()
    }
}

/// How many cells are reached from `start` through the openings without entering a cell of
/// `keep_out`, the start always counted (`DungeonPathfinder.Reach`).
#[must_use]
pub fn reach(graph: &Graph, start: u32, keep_out: Option<&BTreeSet<u32>>) -> usize {
    let mut seen = BTreeSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(c) = queue.pop_front() {
        let Some(n) = graph.get(&c) else { continue };
        for &nb in &n.neighbors {
            if !graph.contains_key(&nb)
                || keep_out.is_some_and(|k| k.contains(&nb))
                || !seen.insert(nb)
            {
                continue;
            }
            queue.push_back(nb);
        }
    }
    seen.len()
}

/// Whether the lava and acid floor cells `floor_cells` shut the patrol in
/// (`HazardFloorsShutIn`). They do when the patrol stands on one, or when keeping out of
/// `hazards` leaves under half the cells the openings join to where it is. Answers too how many
/// cells it reaches and how many are joined, both 0 when there is nothing to weigh.
#[must_use]
pub fn hazard_floors_shut_in(
    graph: &Graph,
    start: u32,
    hazards: Option<&BTreeSet<u32>>,
    floor_cells: Option<&BTreeSet<u32>>,
) -> (bool, usize, usize) {
    let (Some(hazards), Some(floor_cells)) = (hazards, floor_cells) else {
        return (false, 0, 0);
    };
    if floor_cells.is_empty() || hazards.is_empty() || !graph.contains_key(&start) {
        return (false, 0, 0);
    }
    let joined = reach(graph, start, None);
    let reachable = reach(graph, start, Some(hazards));
    let on_one = floor_cells.contains(&start);
    (on_one || reachable * 2 < joined, reachable, joined)
}

/// The hazard cells the patrol keeps out of (`PatrolHazards`). These are `all`, the live set,
/// less the lava and acid floor cells `floor_cells` when the options walk those floors. A floor
/// cell also in `marked_cells`, sighted or marked by hand, is still kept out of. `None` when
/// `all` is.
#[must_use]
pub fn patrol_hazards(
    all: Option<&BTreeSet<u32>>,
    floor_cells: Option<&BTreeSet<u32>>,
    marked_cells: Option<&BTreeSet<u32>>,
    options: Option<&DungeonPatrolOptions>,
) -> Option<BTreeSet<u32>> {
    let all = all?;
    if all.is_empty() {
        return Some(all.clone());
    }
    let avoid = options
        .unwrap_or(&DungeonPatrolOptions::DEFAULT)
        .avoid_hazard_floors;
    let Some(floor_cells) = floor_cells.filter(|_| !avoid) else {
        return Some(all.clone());
    };
    let mut result = all.clone();
    for c in floor_cells {
        if marked_cells.is_none_or(|m| !m.contains(c)) {
            result.remove(c);
        }
    }
    Some(result)
}

/// The nearest cell clear of `hazards` to leave `from_cell` for when the patrol starts on a
/// hazard (`NearestSafeCell`). The nearest neighbour joined by a doorway and no drop comes first.
/// Failing one, the nearest clear cell anywhere, with one within 8 m of `z` before others when
/// `z` is given. `None` when the graph has no such cell.
#[must_use]
pub fn nearest_safe_cell(
    graph: &Graph,
    from_cell: u32,
    hazards: &BTreeSet<u32>,
    z: Option<f32>,
) -> Option<u32> {
    const Z_BAND: f32 = 8.0;
    let from = graph.get(&from_cell)?;
    let mut best_nb: Option<(f64, u32)> = None;
    for &nb in &from.neighbors {
        if hazards.contains(&nb) {
            continue;
        }
        let Some(node) = graph.get(&nb) else { continue };
        if is_drop_edge(from, node) {
            continue;
        }
        let d = (node.x - from.x).powi(2) + (node.y - from.y).powi(2);
        if best_nb.is_none_or(|(b, _)| d < b) {
            best_nb = Some((d, nb));
        }
    }
    if let Some((_, nb)) = best_nb {
        return Some(nb);
    }
    let mut best_2d: Option<(f64, u32)> = None;
    let mut best_z: Option<(f64, u32)> = None;
    for node in graph.values() {
        if node.cell == from_cell || hazards.contains(&node.cell) {
            continue;
        }
        let d = (node.x - from.x).powi(2) + (node.y - from.y).powi(2);
        if best_2d.is_none_or(|(b, _)| d < b) {
            best_2d = Some((d, node.cell));
        }
        if let Some(z) = z {
            if (node.z - z).abs() <= Z_BAND && best_z.is_none_or(|(b, _)| d < b) {
                best_z = Some((d, node.cell));
            }
        }
    }
    best_z.or(best_2d).map(|(_, c)| c)
}

/// The names of objects that mark their cell a hazard (`HazardNamePatterns`), matched anywhere in
/// a name with case ignored.
pub const HAZARD_NAME_PATTERNS: [&str; 8] = [
    "lava",
    "pool of acid",
    "acid pool",
    "pool of fire",
    "pool of cold",
    "cesspool",
    "hot spring",
    "magma",
];

/// A character as an ordinal comparison that ignores case sees it, which is its upper case when
/// that is one character.
fn fold(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// Whether `name` holds one of [`HAZARD_NAME_PATTERNS`] (`IsHazardName`).
#[must_use]
pub fn is_hazard_name(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let hay: Vec<char> = name.chars().map(fold).collect();
    HAZARD_NAME_PATTERNS.iter().any(|pat| {
        let needle: Vec<char> = pat.chars().map(fold).collect();
        hay.windows(needle.len()).any(|w| w == needle.as_slice())
    })
}

/// The whole names of the server's lava and acid sheets, case ignored, which
/// [`HAZARD_NAME_PATTERNS`] misses: the acid of the Olthoi hives and other dungeons is named
/// "Acid" alone, and the lava "Mag-Ma!" or "Mini Mag-Ma!" in quotes.
pub const HAZARD_SHEET_NAMES: [&str; 3] = ["acid", "mag-ma!", "mini mag-ma!"];

/// Whether an object named `name` is a lava or acid sheet: one of [`HAZARD_SHEET_NAMES`] as the
/// whole name less quotes, so "Acid Sceptre" is none. A sheet's cell is walked as a lava or acid
/// floor is ([`HazardSet::note_sheet`]).
#[must_use]
pub fn is_hazard_sheet_name(name: &str) -> bool {
    let whole = name.trim().trim_matches('"');
    HAZARD_SHEET_NAMES
        .iter()
        .any(|n| whole.eq_ignore_ascii_case(n))
}

/// Where the hazard cells a dungeon was found to have are kept between visits
/// (`DungeonHazardStore`). It is one list of cells per landblock, which the plugin host keeps in
/// `DungeonHazards\XXXX.txt`. Every call does its best and fails quietly.
pub trait HazardStore {
    /// The cells kept for `block`, in the order the file has them (`Load`).
    fn load(&self, block: u16) -> Vec<u32>;
    /// Keep `cell` for `block`, merged with what is kept already (`Append`).
    fn append(&self, block: u16, cell: u32);
    /// Drop `cell` from what is kept for `block` (`RemoveCell`).
    fn remove_cell(&self, block: u16, cell: u32);
}

/// The landblock of a cell id.
fn block_of(cell: u32) -> u16 {
    u16::try_from(cell >> 16).unwrap_or(0)
}

/// The live hazard cells of every landblock seen (the hazard part of `WorldObjectCache`). Lava,
/// acid, fire and cold pools are objects the server mostly keeps to itself and are no part of the
/// cell graph, so they are learned here. A landscape object named as a pool marks its cell, a
/// hurt with no enemy near marks the cell the character stands in, the player marks cells by
/// hand, and the floor pictures mark the rest. The version goes up with every cell added, so a
/// running patrol knows to lay its route again. The lines the original writes to its log wait in
/// [`Self::take_log`].
#[derive(Debug, Clone, Default)]
pub struct HazardSet {
    cells: BTreeSet<u32>,
    /// The dungeon cells a lava or acid sheet was sighted in, walked as floor cells are.
    sheets: BTreeSet<u32>,
    version: u32,
    /// The landblock whose kept cells are merged in already, 0 for none.
    seeded_landblock: u16,
    log: Vec<String>,
}

impl HazardSet {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Goes up with every cell added and every clearing (`HazardVersion`).
    #[must_use]
    pub const fn hazard_version(&self) -> u32 {
        self.version
    }

    const fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// The log lines written since last asked.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// A dungeon cell the character took damage from a pool in, `source` naming what hurt
    /// (`RegisterDamageHazardCell`). It is added and kept like a sighted pool, so the patrol goes
    /// round it now and on every later visit. An outdoor cell is never added. True when new.
    pub fn register_damage_hazard_cell(
        &mut self,
        cell_id: u32,
        source: &str,
        store: &dyn HazardStore,
    ) -> bool {
        if cell_id == 0 || cell_id & 0xFFFF < 0x0100 || !self.cells.insert(cell_id) {
            return false;
        }
        self.bump();
        store.append(block_of(cell_id), cell_id);
        self.log.push(format!(
            "[Hazard] took {source} damage in cell 0x{cell_id:08X} (persisted)"
        ));
        true
    }

    /// Whether `cell_id` is a hazard (`IsHazardCell`).
    #[must_use]
    pub fn is_hazard_cell(&self, cell_id: u32) -> bool {
        self.cells.contains(&cell_id)
    }

    /// How many hazard cells there are (`HazardCellCount`).
    #[must_use]
    pub fn hazard_cell_count(&self) -> usize {
        self.cells.len()
    }

    /// The hazard cells of one landblock, in id order (`GetHazardCellsForLandblock`).
    #[must_use]
    pub fn get_hazard_cells_for_landblock(&self, landblock_key: u16) -> Vec<u32> {
        self.cells
            .iter()
            .copied()
            .filter(|&c| block_of(c) == landblock_key)
            .collect()
    }

    /// Mark a cell a hazard by hand (`AddHazardCell`). It is added and kept, and the version
    /// goes up so a running patrol goes round it. True when new.
    pub fn add_hazard_cell(&mut self, cell_id: u32, store: &dyn HazardStore) -> bool {
        if cell_id == 0 || !self.cells.insert(cell_id) {
            return false;
        }
        self.bump();
        store.append(block_of(cell_id), cell_id);
        self.log
            .push(format!("[Hazard] manually marked cell 0x{cell_id:08X}"));
        true
    }

    /// Unmark a cell, from the live set and from what is kept (`RemoveHazardCell`). True when it
    /// was marked.
    pub fn remove_hazard_cell(&mut self, cell_id: u32, store: &dyn HazardStore) -> bool {
        let removed = self.cells.remove(&cell_id);
        store.remove_cell(block_of(cell_id), cell_id);
        if removed {
            self.bump();
        }
        removed
    }

    /// Drop one landblock's live cells and let its kept cells be merged in again on the next
    /// patrol there (`ClearLiveHazards`). What is kept on disk is the caller's to clear.
    pub fn clear_live_hazards(&mut self, landblock_key: u16) {
        self.cells.retain(|&c| block_of(c) != landblock_key);
        self.sheets.retain(|&c| block_of(c) != landblock_key);
        if self.seeded_landblock == landblock_key {
            self.seeded_landblock = 0;
        }
        self.bump();
    }

    /// Drop every live cell and let the kept cells be merged in again (`ClearAllLiveHazards`).
    pub fn clear_all_live_hazards(&mut self) {
        self.cells.clear();
        self.sheets.clear();
        self.seeded_landblock = 0;
        self.bump();
    }

    /// The list of floor pictures changed. The version goes up so a running patrol is laid again
    /// with the floors the list marks now. The original leaves that to the player, who lays the
    /// patrol again by hand.
    pub const fn hazard_textures_changed(&mut self) {
        self.bump();
    }

    /// The hazard cells as they are now (`GetHazardCells`).
    #[must_use]
    pub fn get_hazard_cells(&self) -> BTreeSet<u32> {
        self.cells.clone()
    }

    /// Merge in the cells kept for `landblock_key` from earlier visits, once per landblock, so a
    /// patrol laid on arriving goes round them from its first point (`SeedHazardsFromStore`).
    pub fn seed_hazards_from_store(&mut self, landblock_key: u16, store: &dyn HazardStore) {
        if self.seeded_landblock == landblock_key {
            return;
        }
        self.seeded_landblock = landblock_key;
        let added = store
            .load(landblock_key)
            .into_iter()
            .filter(|&c| self.cells.insert(c))
            .count();
        if added > 0 {
            self.bump();
            self.log.push(format!(
                "[Hazard] seeded {added} persisted hazard cell(s) for landblock 0x{landblock_key:04X}"
            ));
        }
    }

    /// Add the cells the floor pictures mark (`SeedSurfaceHazards`). These are never kept on
    /// disk. They are worked out again from the list on every patrol laid, so a shorter list
    /// drops them.
    pub fn seed_surface_hazards(&mut self, cells: impl IntoIterator<Item = u32>) {
        let added = cells
            .into_iter()
            .filter(|&c| c != 0 && self.cells.insert(c))
            .count();
        if added > 0 {
            self.bump();
            self.log.push(format!(
                "[Hazard] Detector C: {added} EnvCell-surface hazard cell(s) seeded from floor textures"
            ));
        }
    }

    /// A lava or acid sheet ([`is_hazard_sheet_name`]) sighted in dungeon cell `cell_id`. The
    /// cell is walked as a lava or acid floor is: kept out of while that leaves the patrol room,
    /// and never kept on disk. The version goes up so a running patrol is laid again. True when
    /// new.
    pub fn note_sheet(&mut self, cell_id: u32) -> bool {
        if cell_id & 0xFFFF < 0x0100 || !self.sheets.insert(cell_id) {
            return false;
        }
        self.bump();
        true
    }

    /// The dungeon cells a lava or acid sheet was sighted in.
    #[must_use]
    pub fn sheet_cells(&self) -> BTreeSet<u32> {
        self.sheets.clone()
    }

    /// A landscape object just sorted, which marks its cell a hazard when its name is a pool's
    /// (`MaybeRegisterHazard`). The caller passes only landscape objects that are no creature and
    /// no gear, with `cell` the cell the object stands in, or `None` when that cannot be read.
    /// The cell is kept for later visits.
    pub fn maybe_register_hazard(
        &mut self,
        uid: u32,
        name: &str,
        cell: Option<u32>,
        store: &dyn HazardStore,
    ) {
        if !is_hazard_name(name) {
            return;
        }
        let Some(cell_id) = cell.filter(|&c| c != 0) else {
            return;
        };
        if self.cells.insert(cell_id) {
            self.bump();
            store.append(block_of(cell_id), cell_id);
            self.log.push(format!(
                "[Hazard] 0x{uid:08X} '{name}' \u{2192} cell 0x{cell_id:08X} (persisted)"
            ));
        }
    }
}

#[cfg(test)]
#[path = "hazards_tests.rs"]
mod tests;
