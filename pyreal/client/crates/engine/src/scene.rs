//! The retained scene: meshes in the shared vertex and index pools, instances in the instance
//! pool, and the bucket layout the cull pass compacts visible instances into.
//!
//! A bucket is one draw of one mesh with one pipeline (a sub-mesh). Every bucket owns a slice of
//! the visible list as long as its mesh's instance count, and one `draw_indexed_indirect`
//! argument record whose instance count the cull pass fills. The layout changes only when the
//! instance set does; the CPU never sees what was culled.
//!
//! Instances keep their slot for life. Static ones fill the pool from the bottom; dynamic ones
//! (an animated body's parts) live in a region at its top, so the transforms that change every
//! frame go up in one write. A moved instance keeps the transform it was drawn with last frame,
//! for motion vectors; a removed one's slot is written dead and reused.
//!
//! The layout is kept as instances come and go: each mesh's count of instances (through their
//! degrade chains) is kept as they are placed and removed, and each mesh's buckets hold half as
//! many again, so a world streamed in block by block lays its buckets out again only when a mesh
//! outgrows its share or a new mesh is drawn. A freed mesh's slot and pool ranges are reused.

use glam::{Affine3A, Vec3};

use crate::asset::mesh::{MeshData, VERTEX_SIZE};
use crate::object_shaders::Effects;
use crate::pool::Pool;
use crate::{gpu::Gpu, EngineError};

/// Elements of each pool, fixed at start-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolSizes {
    pub vertices: u64,
    pub indices: u64,
    pub instances: u64,
    /// Entries of the visible list: instances times their meshes' draws.
    pub visible: u64,
    pub buckets: u64,
    pub meshes: u64,
    pub terrain_cells: u64,
    /// Words (four floats each) of the cell volumes the ground is cut by.
    pub cuts: u64,
    /// Entries of the terrain cells' lists of cut volumes.
    pub cut_lists: u64,
    /// Cell slots, the outside's included.
    pub cells: u64,
    /// Of `instances`, the slots at the top kept for dynamic instances.
    pub dynamic_instances: u64,
    /// The sun's shadow atlas's side, texels ([`crate::shadows::ATLAS`]; one while resting).
    pub shadow_atlas: u32,
    /// The world's maps and frame lists at their full size: the trail map, the shelter map, the
    /// air's volume, the light clusters, the falls' and the mirrors' lists. While resting each is
    /// one texel or entry; the clusters and falls grow again as frames need.
    pub world_maps: bool,
}

impl Default for PoolSizes {
    /// 256 MiB of vertices, 128 MiB of indices, 256k instances.
    fn default() -> Self {
        Self {
            vertices: 8 << 20,
            indices: 32 << 20,
            instances: 256 << 10,
            visible: 2 << 20,
            buckets: 64 << 10,
            meshes: 64 << 10,
            terrain_cells: 64 << 10,
            cuts: 256 << 10,
            cut_lists: 256 << 10,
            cells: 64 << 10,
            dynamic_instances: 32 << 10,
            shadow_atlas: crate::shadows::ATLAS,
            world_maps: true,
        }
    }
}

impl PoolSizes {
    /// The sizes for an adapter of any kind: smaller vertex, index and visible pools than the
    /// default, still about three times a busy town's use (a discrete GPU never filled the rest).
    #[must_use]
    pub fn for_device(_kind: wgpu::DeviceType) -> Self {
        Self {
            vertices: 5 << 20,
            indices: 20 << 20,
            visible: 1 << 20,
            ..Self::default()
        }
    }

    /// The least pools, a one-texel shadow atlas and the world's maps at their least, for an engine
    /// kept while nothing of the world is drawn (Low-Power, the world list).
    #[must_use]
    pub fn resting() -> Self {
        Self {
            vertices: 64 << 10,
            indices: 256 << 10,
            instances: 4 << 10,
            visible: 16 << 10,
            buckets: 1 << 10,
            meshes: 4 << 10,
            terrain_cells: 1 << 10,
            cuts: 4 << 10,
            cut_lists: 4 << 10,
            cells: 1 << 10,
            dynamic_instances: 1 << 10,
            shadow_atlas: 1,
            world_maps: false,
        }
    }
}

/// The sun's cascades and the weather's shelter map (the last), each with its own visible list
/// and draw arguments.
pub const SHADOW_LISTS: u64 = 5;

/// Which pipeline draws a bucket; buckets are drawn grouped in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PipelineKind {
    Opaque,
    TwoSided,
    Terrain,
    Translucent,
    Additive,
    /// A cobweb's silk ([`crate::webs`]), drawn with the translucent.
    Web,
    /// Glacier ice, drawn after the water over what lies behind it, writing its depth.
    Ice,
    /// A basin's water ([`crate::fountains`]): drawn with the ice as water while water is drawn
    /// as water, else with the translucent.
    Pool,
}

impl PipelineKind {
    pub const ALL: [Self; 8] = [
        Self::Opaque,
        Self::TwoSided,
        Self::Terrain,
        Self::Translucent,
        Self::Additive,
        Self::Web,
        Self::Ice,
        Self::Pool,
    ];

    /// Drawn into the G-buffer (rather than forward, after lighting).
    #[must_use]
    pub fn deferred(self) -> bool {
        matches!(self, Self::Opaque | Self::TwoSided | Self::Terrain)
    }

    /// Drawn after the translucent, seen through, where its object is faded
    /// ([`Scene::sorted_faded`]).
    #[must_use]
    pub fn faded(self) -> bool {
        matches!(self, Self::Opaque | Self::TwoSided)
    }
}

/// One draw of a mesh: its indices in the index pool and what draws them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    pub first_index: u32,
    pub index_count: u32,
    pub material: u32,
    pub pipeline: PipelineKind,
    /// What its polygons' marks ask of the object shader, beside its material.
    pub marks: Effects,
}

/// A mesh in the pools.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub first_vertex: u64,
    pub vertex_count: u64,
    pub first_index: u64,
    pub index_count: u64,
    pub draws: Vec<Draw>,
    /// What any of its polygons' marks ask of the object shader.
    pub marks: Effects,
    pub center: Vec3,
    pub radius: f32,
    /// Its triangles' mean edge, model units; zero when it has none.
    pub edge: f32,
    /// The coarser mesh drawn from [`Self::lod_switch`] metres on ([`LOD_NONE`] when there is
    /// none, [`LOD_NOTHING`] when nothing is drawn there).
    pub lod_next: u32,
    pub lod_switch: f32,
    /// How it turns to the eye where its degrade chain draws it: the dats' `degrade_mode`
    /// ([`BILLBOARD_NONE`] for none, 2 a full card, 3 to 5 about the part's x, y or z).
    pub billboard: u32,
    /// The mesh whose pool ranges it draws (a variant's base); `None` when it owns its own.
    pub shares: Option<MeshId>,
    /// Whether it is in the pools; a freed mesh's slot waits to be reused.
    pub live: bool,
}

/// Bytes a mesh takes in the cull pass's mesh table (`cull.wgsl` `MeshInfo`).
const MESH_INFO_SIZE: u64 = 48;

/// The mean length of `mesh`'s triangles' edges, model units.
fn mean_edge(mesh: &MeshData) -> f32 {
    let at = |i: u32| {
        mesh.vertices
            .get(i as usize)
            .map(|v| Vec3::from(v.position))
    };
    let (mut sum, mut n) = (0.0f64, 0u32);
    for &[i, j, k] in mesh.indices.as_chunks::<3>().0 {
        if let (Some(a), Some(b), Some(c)) = (at(i), at(j), at(k)) {
            sum += f64::from(a.distance(b) + b.distance(c) + c.distance(a));
            n += 3;
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let mean = if n == 0 {
        0.0
    } else {
        (sum / f64::from(n)) as f32
    };
    mean
}

/// A mesh drawn with the part's own frame.
pub const BILLBOARD_NONE: u32 = 1;
/// An instance's sway word for a posed body ([`crate::skin`]): its vertices carry where they
/// stood last frame, for motion.
pub const SKINNED: u32 = 0x8000_0000;
/// An impostor: turned about its upright axis to face the eye, its picture the view nearest.
pub const IMPOSTOR_MODE: u32 = 6;
/// A shape for the sun's shadows alone: the view steps over it to the level after it.
pub const SHADOW_MODE: u32 = 7;
/// Where a visible entry's material word keeps the drawn level's billboard mode.
pub const BILLBOARD_SHIFT: u32 = 24;
/// A visible entry's material word for a picture that scrolls ([`Scene::mark_scrolling`]): the
/// shaders read its scroll from the material only then.
pub const DRAW_SCROLLS: u32 = 1 << 31;

/// Entries at the end of the visible list that hold this frame's translucent draws, sorted far
/// to near.
pub const SORTED_ENTRIES: u64 = 16 << 10;

/// No coarser level.
pub const LOD_NONE: u32 = u32::MAX;
/// Past the switch, nothing is drawn.
pub const LOD_NOTHING: u32 = u32::MAX - 1;
/// Levels one instance's chain may walk.
pub const LOD_STEPS: usize = 8;
/// A level no bigger round than this, metres, is too small to see: it stands in for the next
/// ([`Scene::stands_in_for`]).
pub const STAND_IN: f32 = 0.1;
/// How many times bigger round the next level must be than a stand-in.
pub const STAND_IN_RATIO: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MeshId(pub u32);

/// One placed mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub mesh: MeshId,
    pub transform: Affine3A,
    /// Last frame's transform, for motion vectors.
    pub previous: Affine3A,
    /// The object it belongs to, for selection later.
    pub object: u32,
    /// The cell slot it is seen through ([`crate::cells::OUTSIDE`] outdoors).
    pub cell: u32,
    /// How the wind sways it: half floats of how much (the pack's `wind`) and its height,
    /// [`sway`]; zero for not at all.
    pub sway: u32,
}

/// An [`Instance::sway`] word: half floats of how much the wind sways it, and its height.
#[must_use]
pub fn sway(amount: f32, height: f32) -> u32 {
    let h = |v: f32| u32::from(half_bits(v));
    h(amount) | (h(height) << 16)
}

/// A float's half-precision bits (positive, finite values; rounded toward zero).
fn half_bits(v: f32) -> u16 {
    let b = v.clamp(0.0, 65_000.0).to_bits();
    let exp = i32::try_from((b >> 23) & 0xFF).unwrap_or(0) - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let out = ((exp as u32) << 10) | ((b >> 13) & 0x3FF);
    #[allow(clippy::cast_possible_truncation)]
    let out = out as u16;
    out
}

/// The cell slot's bits of an instance's cell word; the top byte is its fade.
pub const CELL_BITS: u32 = 0x00FF_FFFF;

/// Cell word `word` faded out at least `fade` of the way (0 to 1). Wholly faded, an instance is
/// left out of the view and still casts its shadow: a body seen from its own eyes.
#[must_use]
pub fn fade_more(word: u32, fade: f32) -> u32 {
    if fade <= 0.0 {
        return word;
    }
    let own = f32::from(u8::try_from(word >> 24).unwrap_or(u8::MAX)) / 255.0;
    faded(word, own.max(fade))
}

/// An instance's cell word: cell slot `cell` and how far the object is faded out, `translucency`
/// 0 (opaque) to 1 (gone). A faded object is drawn screen-door (a share of its pixels each frame,
/// a different share the next), which the temporal resolve blends into see-through.
#[must_use]
pub fn faded(cell: u32, translucency: f32) -> u32 {
    let t = pyreal_primitives::num::to_i32(translucency.clamp(0.0, 1.0) * 255.0);
    let t = u32::try_from(t).unwrap_or(0).min(255);
    (cell & CELL_BITS) | (t << 24)
}

/// The bytes of one instance record.
pub const INSTANCE_SIZE: u64 = 112;
/// The bytes of one indirect argument record.
pub const ARGS_SIZE: u64 = 20;

fn rows(out: &mut Vec<u8>, a: &Affine3A) {
    let m = a.matrix3;
    let t = a.translation;
    for r in 0..3 {
        let row = [m.x_axis[r], m.y_axis[r], m.z_axis[r], t[r]];
        for v in row {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// The mesh word of an empty slot: the cull pass skips it.
pub const DEAD: u32 = u32::MAX;

impl Instance {
    /// An instance of `mesh` standing still at `transform`.
    #[must_use]
    pub fn at(mesh: MeshId, transform: Affine3A, object: u32, cell: u32) -> Self {
        Self {
            mesh,
            transform,
            previous: transform,
            object,
            cell,
            sway: 0,
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        rows(out, &self.transform);
        rows(out, &self.previous);
        for v in [self.mesh.0, self.object, self.cell, self.sway] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }

    /// An empty slot's record.
    pub fn write_dead(out: &mut Vec<u8>) {
        out.extend(std::iter::repeat_n(0, 96));
        for v in [DEAD, u32::MAX, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

fn write_slot(slot: Option<&Instance>, out: &mut Vec<u8>) {
    match slot {
        Some(i) => i.write(out),
        None => Instance::write_dead(out),
    }
}

/// The slots of the instance pool the cull pass walks: the static ones used, then the dynamic
/// ones from their region's base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CullRange {
    pub static_count: u32,
    pub dynamic_base: u32,
    pub dynamic_count: u32,
}

impl CullRange {
    /// Invocations the cull pass runs.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.static_count + self.dynamic_count
    }
}

/// One draw of the ground, for the depth prepass: its indices and its instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundDraw {
    pub first_index: u32,
    pub index_count: u32,
    pub instance: u32,
}

/// The least sphere round spheres `(a, ra)` and `(b, rb)`.
fn enclose(a: Vec3, ra: f32, b: Vec3, rb: f32) -> (Vec3, f32) {
    let d = a.distance(b);
    if d + rb <= ra {
        return (a, ra);
    }
    if d + ra <= rb {
        return (b, rb);
    }
    let r = (d + ra + rb) * 0.5;
    (a + (b - a) * ((r - ra) / d.max(1e-6)), r)
}

/// Whether a sphere lies wholly off the part of the screen `r` covers (the cull pass's test).
fn outside_rect(r: &crate::cells::Rect, view_proj: &glam::Mat4, center: Vec3, radius: f32) -> bool {
    if *r == crate::cells::FULL {
        return false;
    }
    let (r0, r1, r3) = (view_proj.row(0), view_proj.row(1), view_proj.row(3));
    [
        r0 - r3 * r[0],
        r3 * r[2] - r0,
        r1 - r3 * r[1],
        r3 * r[3] - r1,
    ]
    .iter()
    .any(|p| p.truncate().dot(center) + p.w < -radius * p.truncate().length())
}

/// What a mesh's instances are tested by as casters: the cull pass's mesh table, kept here.
#[derive(Debug, Clone, Copy)]
struct CasterMesh {
    center: Vec3,
    radius: f32,
    /// Where its distance is measured from ([`Scene::measured_from`]).
    own: Vec3,
    next: u32,
    switch: f32,
    shadow_shape: bool,
}

/// An outdoor instance as [`Scene::casters`] tests it.
#[derive(Debug, Clone, Copy)]
struct Caster {
    center: Vec3,
    radius: f32,
    own: Vec3,
    /// What its distance is multiplied by for its height scale.
    nearer: f32,
    mesh: u32,
}

/// A slot with nothing that casts: no test reaches it.
const NO_CASTER: Caster = Caster {
    center: Vec3::ZERO,
    radius: f32::NEG_INFINITY,
    own: Vec3::ZERO,
    nearer: 0.0,
    mesh: 0,
};

/// Still casters tested together first.
const CASTER_GROUP: usize = 32;

/// The sphere round `casters`, from the middle of their box.
fn round_all(casters: &[Caster]) -> (Vec3, f32) {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let casters = || casters.iter().filter(|c| c.radius >= 0.0);
    if casters().next().is_none() {
        return (Vec3::ZERO, f32::NEG_INFINITY);
    }
    for c in casters() {
        lo = lo.min(c.center);
        hi = hi.max(c.center);
    }
    let mid = (lo + hi) * 0.5;
    let far = casters()
        .map(|c| mid.distance(c.center) + c.radius)
        .fold(0.0, f32::max);
    (mid, far + 0.05)
}

/// What a caster must reach to be drawn into one cascade, as `cull.wgsl` tests it.
#[derive(Debug, Clone, Copy)]
pub struct CasterTest {
    /// The cascade: its bit in [`Scene::casters`]' marks.
    pub cascade: usize,
    pub planes: [glam::Vec4; 6],
    pub sides: [glam::Vec4; 4],
    /// The way and length its shadows fall.
    pub fall: Vec3,
    pub forward: Vec3,
    pub start: f32,
    pub far: f32,
    /// How much farther its casters seem to the degrade.
    pub coarser: f32,
}

impl CasterTest {
    /// Whether a sphere may cast into the cascade; `false` only where the cull pass drops it too.
    fn reached(&self, c: Vec3, r: f32, eye: Vec3) -> bool {
        if self.planes.iter().any(|p| p.truncate().dot(c) + p.w < -r) {
            return false;
        }
        let e = c + self.fall;
        if self.sides.iter().any(|p| {
            let n = p.truncate();
            n.dot(c) + p.w < -r && n.dot(e) + p.w < -r
        }) {
            return false;
        }
        let (dc, de) = (self.forward.dot(c - eye), self.forward.dot(e - eye));
        !(dc + r < self.start && de + r < self.start || dc - r > self.far && de - r > self.far)
    }
}

/// Marks each level of `mesh`'s chain that `cull.wgsl` may draw at distance `d`.
fn mark_levels(
    meshes: &[CasterMesh],
    mesh: u32,
    d: f32,
    t: &CasterTest,
    finer: f32,
    marks: &mut [u8],
) {
    let bit = 1u8 << t.cascade;
    let mut at = mesh as usize;
    // Whether the level before may be crossfading into this one, whatever its own switch.
    let mut fading = false;
    for step in 0..=LOD_STEPS {
        let (Some(level), Some(mark)) = (meshes.get(at), marks.get_mut(at)) else {
            return;
        };
        let last = level.next == LOD_NONE || level.shadow_shape || step == LOD_STEPS;
        let near = d * t.coarser.min(1.0) / level.switch;
        // Not a number keeps it.
        let drawn = last || near.is_nan() || near < 1.01;
        if drawn || fading {
            *mark |= bit;
        }
        // The crossfade starts at three quarters of the switch.
        let far = d * t.coarser.max(1.0) * finer.max(1.0) / level.switch;
        if last || far < 0.74 || level.next == LOD_NOTHING {
            return;
        }
        fading = drawn;
        at = level.next as usize;
    }
}

/// One bucket of the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bucket {
    pub mesh: MeshId,
    pub draw: Draw,
    /// Where its slice of the visible list starts, and how long it is.
    pub list_base: u32,
    pub capacity: u32,
}

/// What the scene holds, for the viewer's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneCounts {
    pub meshes: usize,
    pub instances: usize,
    pub buckets: usize,
    /// Triangles of every instance, before culling.
    pub triangles: u64,
    pub vertices_used: u64,
    pub indices_used: u64,
    pub visible_entries: u64,
}

/// The GPU-resident scene.
#[derive(Debug)]
pub struct Scene {
    pub sizes: PoolSizes,
    pub vertices: Pool,
    pub indices: Pool,
    pub instances: Pool,
    pub terrain_cells: Pool,
    /// The cell volumes the ground is cut by, and each terrain cell's list of them.
    pub cuts: Pool,
    pub cut_lists: Pool,
    /// Per cell slot, the screen rectangle the portal walk saw it through.
    pub cell_rects: wgpu::Buffer,
    /// Per mesh: bounding sphere, and its buckets' range in `mesh_buckets`.
    pub mesh_table: wgpu::Buffer,
    pub mesh_buckets: wgpu::Buffer,
    /// Per bucket: its list base and material.
    pub bucket_table: wgpu::Buffer,
    /// The indirect arguments the cull pass fills, and the template they are reset from.
    pub args: wgpu::Buffer,
    pub args_template: wgpu::Buffer,
    /// The compacted visible list: `(instance, material)` per entry; then, each as long, the
    /// lists of the sun's cascades and the shelter map ([`SHADOW_LISTS`]).
    pub visible: wgpu::Buffer,
    /// The cascades' and the shelter map's draw arguments, one bucket table each, and their
    /// template.
    pub shadow_args: wgpu::Buffer,
    pub shadow_args_template: wgpu::Buffer,
    meshes: Vec<Mesh>,
    /// Freed mesh slots, reused first.
    free_meshes: Vec<u32>,
    /// Per mesh: live instances drawing it somewhere in their degrade chains, and the share of
    /// the visible list its buckets hold in the layout.
    chain_count: Vec<u32>,
    capacity: Vec<u32>,
    /// Per mesh: the use clock when it was made or its last instance went ([`Self::unused_since`]).
    unused_since: Vec<u64>,
    /// Ticks as meshes fall unused; a cleared world's all fall unused at one tick.
    use_clock: u64,
    /// The acid's and lava's sheets among the meshes, by mesh id: each one's outline, whose bodies'
    /// lips [`crate::ooze::Bodies`] draws.
    // ORDER-OK: looked up by id, never iterated.
    pub sheets: std::collections::HashMap<u32, Vec<crate::ooze::SheetPart>>,
    /// While this holds a list, each sub-mesh added is noted: its first index and its triangles'
    /// corners.
    pub noted_cards: Option<Vec<(u32, Vec<crate::asset::mesh::Vertex>)>>,
    /// A degrade link changed under placed instances: the counts are taken again.
    recount: bool,
    /// Every degrade level gives way at its switch at once, as retail's did, with no crossfade.
    pub hard_switches: bool,
    /// Times the bucket layout was made.
    layouts: u64,
    /// Meshes kept whatever draws them (the previews', the cover's).
    pinned: std::collections::BTreeSet<u32>,
    /// Bumped whenever a static instance is placed, moved or taken out.
    static_epoch: u64,
    /// Per static slot, its instance as [`Self::casters`] tests it.
    still: Vec<Caster>,
    /// The dynamic slots' likewise, both as the cull pass was last given them.
    moving: Vec<Caster>,
    /// The sphere round each [`CASTER_GROUP`] of `still`: neighbours were mostly placed together.
    groups: Vec<(Vec3, f32)>,
    /// Static slots, and the dynamic region's from its base; `None` is free.
    placed: Vec<Option<Instance>>,
    dynamic: Vec<Option<Instance>>,
    free_static: Vec<u32>,
    free_dynamic: Vec<u32>,
    /// Static instances refused for want of room.
    refused: u64,
    alive: usize,
    buckets: Vec<Bucket>,
    /// Per mesh, as the cull pass has it.
    caster_meshes: Vec<CasterMesh>,
    ground: Vec<GroundDraw>,
    /// Instances with a translucent or additive draw somewhere in their degrade chain, and those
    /// that draw ground.
    translucent: std::collections::BTreeSet<u32>,
    /// Instances faded by their own translucency (their cell word's top byte).
    faded: std::collections::BTreeSet<u32>,
    /// Translucent instances left out of the view that still stop a click ([`Self::pick_only`]).
    picked_only: std::collections::BTreeSet<u32>,
    /// Materials whose pictures scroll.
    scrolling: std::collections::HashSet<u32>,
    ground_instances: std::collections::BTreeSet<u32>,
    ground_dirty: bool,
    /// The bucket layout must be made again.
    dirty: bool,
    /// Static slots from here on are not written yet; below it, `stale` lists the rewritten.
    instances_written: usize,
    stale: Vec<u32>,
    /// The dynamic slots to write, `lo..hi`.
    stale_dynamic: Option<(u32, u32)>,
    /// Instances moved this frame, whose previous transforms settle once it is drawn.
    moved: Vec<u32>,
    terrain_used: u64,
}

impl Scene {
    /// The bytes of the pools and the tables the cull pass reads.
    #[must_use]
    pub fn buffer_bytes(&self) -> u64 {
        let pools = [
            &self.vertices,
            &self.indices,
            &self.instances,
            &self.terrain_cells,
            &self.cuts,
            &self.cut_lists,
        ];
        let tables = [
            &self.cell_rects,
            &self.mesh_table,
            &self.mesh_buckets,
            &self.bucket_table,
            &self.args,
            &self.args_template,
            &self.visible,
            &self.shadow_args,
            &self.shadow_args_template,
        ];
        pools.iter().map(|p| p.buffer.size()).sum::<u64>()
            + tables.iter().map(|b| b.size()).sum::<u64>()
    }

    /// Allocates every pool once.
    ///
    /// # Errors
    /// A pool of 4 GiB or more.
    pub fn new(gpu: &Gpu, sizes: PoolSizes) -> Result<Self, EngineError> {
        use wgpu::BufferUsages as U;
        let device = &gpu.device;
        if sizes.dynamic_instances > sizes.instances {
            return Err(EngineError::Device(
                "more dynamic instances than instances".into(),
            ));
        }
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | U::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // Outside corners' edges lie among the vertices, for the shaders to read.
        let edges = if cfg!(feature = "natural-edges") {
            U::STORAGE
        } else {
            U::empty()
        };
        // The pools the rays are traced through feed the ray-tracing structures, and the bounce
        // light's rays read their hits' texture coordinates from them.
        let blas = if gpu.rays() {
            U::BLAS_INPUT | U::STORAGE
        } else {
            U::empty()
        };
        Ok(Self {
            vertices: Pool::new(
                device,
                "vertex pool",
                VERTEX_SIZE,
                sizes.vertices,
                U::VERTEX | edges | blas,
            )?,
            indices: Pool::new(device, "index pool", 4, sizes.indices, U::INDEX | blas)?,
            instances: Pool::new(
                device,
                "instance pool",
                INSTANCE_SIZE,
                sizes.instances,
                U::STORAGE,
            )?,
            terrain_cells: Pool::new(
                device,
                "terrain cells",
                crate::terrain::CELL_RECORD_SIZE,
                sizes.terrain_cells,
                U::STORAGE,
            )?,
            cuts: Pool::new(device, "cut volumes", 16, sizes.cuts, U::STORAGE)?,
            cut_lists: Pool::new(device, "cut lists", 4, sizes.cut_lists, U::STORAGE)?,
            cell_rects: buffer("cell rectangles", sizes.cells * 16, U::STORAGE),
            mesh_table: buffer("mesh table", sizes.meshes * MESH_INFO_SIZE, U::STORAGE),
            mesh_buckets: buffer("mesh buckets", sizes.buckets * 4, U::STORAGE),
            bucket_table: buffer("bucket table", sizes.buckets * 8, U::STORAGE),
            args: buffer(
                "draw arguments",
                sizes.buckets * ARGS_SIZE,
                U::STORAGE | U::INDIRECT,
            ),
            args_template: buffer(
                "draw argument template",
                sizes.buckets * ARGS_SIZE,
                U::COPY_SRC,
            ),
            visible: buffer(
                "visible list",
                sizes.visible * 8 * (1 + SHADOW_LISTS),
                U::STORAGE,
            ),
            shadow_args: buffer(
                "shadow draw arguments",
                sizes.buckets * ARGS_SIZE * SHADOW_LISTS,
                U::STORAGE | U::INDIRECT | U::COPY_SRC,
            ),
            shadow_args_template: buffer(
                "shadow draw argument template",
                sizes.buckets * ARGS_SIZE * SHADOW_LISTS,
                U::COPY_SRC,
            ),
            sizes,
            meshes: Vec::new(),
            free_meshes: Vec::new(),
            chain_count: Vec::new(),
            capacity: Vec::new(),
            unused_since: Vec::new(),
            use_clock: 1,
            sheets: std::collections::HashMap::new(),
            noted_cards: None,
            recount: false,
            hard_switches: false,
            layouts: 0,
            pinned: std::collections::BTreeSet::new(),
            static_epoch: 0,
            still: Vec::new(),
            moving: Vec::new(),
            groups: Vec::new(),
            placed: Vec::new(),
            dynamic: Vec::new(),
            free_static: Vec::new(),
            free_dynamic: Vec::new(),
            refused: 0,
            alive: 0,
            buckets: Vec::new(),
            caster_meshes: Vec::new(),
            ground: Vec::new(),
            translucent: std::collections::BTreeSet::new(),
            faded: std::collections::BTreeSet::new(),
            picked_only: std::collections::BTreeSet::new(),
            scrolling: std::collections::HashSet::new(),
            ground_instances: std::collections::BTreeSet::new(),
            ground_dirty: false,
            dirty: true,
            instances_written: 0,
            stale: Vec::new(),
            stale_dynamic: None,
            moved: Vec::new(),
            terrain_used: 0,
        })
    }

    /// Puts `mesh` into the pools, one draw per sub-mesh with the material and pipeline
    /// `classify` gives it (`None` leaves the sub-mesh out).
    ///
    /// # Errors
    /// A pool is full.
    pub fn add_mesh(
        &mut self,
        gpu: &Gpu,
        mesh: &MeshData,
        mut classify: impl FnMut(usize) -> Option<(u32, PipelineKind)>,
    ) -> Result<MeshId, EngineError> {
        crate::frame_work::note(|w| w.meshes += 1);
        let id = self.next_mesh_id()?;
        let nv = mesh.vertices.len() as u64;
        let ni = mesh.indices.len() as u64;
        let first_vertex = self.vertices.alloc(nv)?;
        let first_index = match self.indices.alloc(ni) {
            Ok(i) => i,
            Err(e) => {
                self.vertices.free(first_vertex, nv);
                return Err(e);
            }
        };
        let mut bytes = Vec::with_capacity(mesh.vertices.len() * 32);
        for v in &mesh.vertices {
            v.write(&mut bytes);
        }
        self.vertices.write(&gpu.queue, first_vertex, &bytes);
        // Indices are stored pool-absolute, so every draw's base vertex is zero.
        let base = u32::try_from(first_vertex).unwrap_or(0);
        let idx: Vec<u8> = mesh
            .indices
            .iter()
            .flat_map(|i| (i + base).to_le_bytes())
            .collect();
        self.indices.write(&gpu.queue, first_index, &idx);
        let fi = u32::try_from(first_index).unwrap_or(0);
        let marks = mesh
            .submeshes
            .iter()
            .fold(Effects::NONE, |a, s| a.and(mesh.marks(s)));
        if let Some(cards) = self.noted_cards.as_mut() {
            for s in &mesh.submeshes {
                let at = s.first_index as usize..(s.first_index + s.index_count) as usize;
                let corners = mesh.indices.get(at).unwrap_or_default().iter();
                let corners = corners.filter_map(|&i| mesh.vertices.get(i as usize).copied());
                cards.push((fi + s.first_index, corners.collect()));
            }
        }
        let draws = mesh
            .submeshes
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                classify(k).map(|(material, pipeline)| Draw {
                    first_index: fi + s.first_index,
                    index_count: s.index_count,
                    material,
                    pipeline,
                    marks: mesh.marks(s),
                })
            })
            .collect();
        self.put_mesh(
            id,
            Mesh {
                first_vertex,
                vertex_count: nv,
                first_index,
                index_count: ni,
                draws,
                marks,
                center: Vec3::from(mesh.center),
                radius: mesh.radius,
                edge: mean_edge(mesh),
                lod_next: LOD_NONE,
                lod_switch: f32::MAX,
                billboard: BILLBOARD_NONE,
                shares: None,
                live: true,
            },
        );
        Ok(id)
    }

    /// A slot for a new mesh: a freed one, else the next.
    fn next_mesh_id(&mut self) -> Result<MeshId, EngineError> {
        if let Some(&id) = self.free_meshes.last() {
            return Ok(MeshId(id));
        }
        let id = u32::try_from(self.meshes.len()).unwrap_or(u32::MAX);
        if u64::from(id) >= self.sizes.meshes {
            return Err(EngineError::PoolFull("mesh table", 1));
        }
        Ok(MeshId(id))
    }

    fn put_mesh(&mut self, id: MeshId, mesh: Mesh) {
        let i = id.0 as usize;
        if i < self.meshes.len() {
            self.free_meshes.pop();
            self.meshes[i] = mesh;
            self.chain_count[i] = 0;
            self.unused_since[i] = self.use_clock;
        } else {
            self.meshes.push(mesh);
            self.chain_count.push(0);
            self.capacity.push(0);
            self.unused_since.push(self.use_clock);
        }
    }

    /// Takes mesh `id` out of the pools: its ranges (when it owns them) are freed and its slot
    /// is reused. Nothing may draw it any more: no instance, no other mesh's degrade link and no
    /// variant of it.
    /// Writes `bytes` (vertices in the pool's layout) over the start of `mesh`'s own vertices;
    /// whether they fit.
    pub fn write_vertices(&self, queue: &wgpu::Queue, mesh: MeshId, bytes: &[u8]) -> bool {
        let Some(m) = self.mesh(mesh).filter(|m| m.live && m.shares.is_none()) else {
            return false;
        };
        if bytes.len() as u64 > m.vertex_count * VERTEX_SIZE {
            return false;
        }
        self.vertices.write(queue, m.first_vertex, bytes);
        true
    }

    /// Whether a live instance draws `mesh` anywhere in its degrade chain; `None` while the counts
    /// wait to be taken again.
    #[must_use]
    pub fn drawn_by_any(&self, mesh: MeshId) -> Option<bool> {
        if self.recount {
            return None;
        }
        Some(self.chain_count.get(mesh.0 as usize).copied().unwrap_or(0) > 0)
    }

    pub fn free_mesh(&mut self, id: MeshId) {
        let Some(m) = self.meshes.get_mut(id.0 as usize) else {
            return;
        };
        if !m.live {
            return;
        }
        if m.shares.is_none() {
            self.vertices.free(m.first_vertex, m.vertex_count);
            self.indices.free(m.first_index, m.index_count);
        }
        m.live = false;
        self.sheets.remove(&id.0);
        m.draws.clear();
        m.lod_next = LOD_NONE;
        m.lod_switch = f32::MAX;
        m.billboard = BILLBOARD_NONE;
        m.shares = None;
        m.vertex_count = 0;
        m.index_count = 0;
        self.pinned.remove(&id.0);
        if self.capacity[id.0 as usize] > 0 {
            self.dirty = true;
        }
        self.free_meshes.push(id.0);
    }

    /// Keeps `mesh` (and what it degrades to) whatever draws it, until [`Self::unpin`].
    pub fn pin(&mut self, mesh: MeshId) {
        self.pinned.insert(mesh.0);
    }

    pub fn unpin(&mut self, mesh: MeshId) {
        self.pinned.remove(&mesh.0);
    }

    /// When `mesh` was made or its last instance went, on a clock that ticks as meshes fall
    /// unused: what eviction frees first is the smallest. Nought for no such mesh.
    #[must_use]
    pub fn unused_since(&self, mesh: MeshId) -> u64 {
        self.unused_since.get(mesh.0 as usize).copied().unwrap_or(0)
    }

    /// The pinned meshes.
    pub fn pinned(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.pinned.iter().map(|&m| MeshId(m))
    }

    /// Every live mesh's id.
    pub fn live_meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.meshes
            .iter()
            .enumerate()
            .filter(|(_, m)| m.live)
            .map(|(i, _)| MeshId(u32::try_from(i).unwrap_or(u32::MAX)))
    }

    /// A mesh drawing `base`'s vertices and indices with other materials (a palette or texture
    /// variant): one draw per sub-mesh of `submeshes` (`base`'s own, in order) as `classify`
    /// gives it.
    ///
    /// # Errors
    /// The mesh table is full.
    pub fn add_mesh_variant(
        &mut self,
        base: MeshId,
        submeshes: &[crate::asset::mesh::SubMesh],
        mut classify: impl FnMut(usize) -> Option<(u32, PipelineKind)>,
    ) -> Result<MeshId, EngineError> {
        let id = self.next_mesh_id()?;
        let Some(b) = self.meshes.get(base.0 as usize).filter(|b| b.live) else {
            return Err(EngineError::PoolFull("mesh table", 0));
        };
        let owner = b.shares.unwrap_or(base);
        let fi = u32::try_from(b.first_index).unwrap_or(0);
        // Its polygons are the base's, whose marks any of its sub-meshes may hold.
        let marks = b.marks;
        let draws = submeshes
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                classify(k).map(|(material, pipeline)| Draw {
                    first_index: fi + s.first_index,
                    index_count: s.index_count,
                    material,
                    pipeline,
                    marks,
                })
            })
            .collect();
        let mesh = Mesh {
            draws,
            lod_next: LOD_NONE,
            lod_switch: f32::MAX,
            billboard: BILLBOARD_NONE,
            shares: Some(owner),
            ..b.clone()
        };
        self.put_mesh(id, mesh);
        Ok(id)
    }

    /// `mesh` turns to the eye as degrade mode `mode` says, where its chain draws it. A mesh
    /// keeps the first mode it is given.
    pub fn set_billboard(&mut self, mesh: MeshId, mode: u32) {
        if let Some(m) = self.meshes.get_mut(mesh.0 as usize) {
            if m.billboard == BILLBOARD_NONE && (2..=SHADOW_MODE).contains(&mode) {
                m.billboard = mode;
                if self.capacity[mesh.0 as usize] > 0 {
                    self.dirty = true;
                }
            }
        }
    }

    /// From `switch` metres on, `mesh` draws as `next` (`None`: nothing). A mesh keeps the first
    /// link it is given.
    pub fn set_lod(&mut self, mesh: MeshId, next: Option<MeshId>, switch: f32) {
        if let Some(m) = self.meshes.get_mut(mesh.0 as usize) {
            if m.lod_next == LOD_NONE && next != Some(mesh) {
                m.lod_next = next.map_or(LOD_NOTHING, |n| n.0);
                m.lod_switch = switch;
                if self.chain_count[mesh.0 as usize] > 0 {
                    self.recount = true;
                }
                self.dirty = true;
            }
        }
    }

    /// Puts `shape` after `last` in its degrade chain, before what `last` gives way to, for the
    /// sun's shadows alone. Where nothing follows `last` it takes over `from` metres on.
    pub fn insert_shadow_shape(&mut self, last: MeshId, shape: MeshId, from: f32) {
        let Some(m) = self.meshes.get_mut(last.0 as usize) else {
            return;
        };
        if last == shape || m.lod_next == shape.0 {
            return;
        }
        let after = (m.lod_next, m.lod_switch);
        if m.lod_next == LOD_NONE {
            m.lod_switch = from;
        }
        m.lod_next = shape.0;
        if let Some(s) = self.meshes.get_mut(shape.0 as usize) {
            (s.lod_next, s.lod_switch) = after;
        }
        self.set_billboard(shape, SHADOW_MODE);
        if self.chain_count[last.0 as usize] > 0 {
            self.recount = true;
        }
        self.dirty = true;
    }

    /// The level the view draws after `level`, stepping over a shape for the shadows alone.
    fn view_next(&self, level: &Mesh) -> u32 {
        match self.meshes.get(level.lod_next as usize) {
            Some(next) if next.billboard == SHADOW_MODE => next.lod_next,
            _ => level.lod_next,
        }
    }

    /// The sphere round `mesh` and every coarser mesh it degrades to (model space), by which an
    /// instance of it is culled: a near level far smaller than its far one (an empty stand-in
    /// for a model drawn otherwise near) never hides the far one with it.
    #[must_use]
    pub fn chain_sphere(&self, mesh: MeshId) -> (Vec3, f32) {
        let Some(first) = self.meshes.get(mesh.0 as usize) else {
            return (Vec3::ZERO, 0.0);
        };
        let (mut center, mut radius) = (first.center, first.radius);
        for m in self.lod_chain(mesh).into_iter().skip(1) {
            let Some(m) = self.meshes.get(m.0 as usize) else {
                continue;
            };
            (center, radius) = enclose(center, radius, m.center, m.radius);
        }
        (center, radius)
    }

    /// Instance `id`'s sphere in render space, the one the cull pass tests: its chain's
    /// ([`Self::chain_sphere`]) placed and scaled as the instance is.
    #[must_use]
    pub fn instance_sphere(&self, id: u32) -> Option<(Vec3, f32)> {
        let inst = self.instance(id)?;
        let m = inst.transform.matrix3;
        let scale = m
            .x_axis
            .length()
            .max(m.y_axis.length())
            .max(m.z_axis.length());
        let (center, radius) = self.chain_sphere(inst.mesh);
        Some((inst.transform.transform_point3(center), radius * scale))
    }

    /// The level `mesh` stands in for: the next of its chain, where `mesh` is too small to see
    /// ([`STAND_IN`]) and that one is far bigger ([`STAND_IN_RATIO`]), as a model whose near look something else draws (a
    /// waterfall's curtain, which Pyreal's own falling water takes the place of up close).
    #[must_use]
    pub fn stands_in_for(&self, mesh: MeshId) -> Option<MeshId> {
        let m = self.meshes.get(mesh.0 as usize)?;
        if m.radius > STAND_IN || m.lod_next >= LOD_NOTHING {
            return None;
        }
        let next = self.meshes.get(m.lod_next as usize)?;
        (next.radius > STAND_IN && next.radius > m.radius * STAND_IN_RATIO)
            .then_some(MeshId(m.lod_next))
    }

    /// Where an instance of `mesh` is measured from for its degrade, in model space: its own
    /// centre, or that of the level it stands in for ([`Self::stands_in_for`]), so the chain
    /// switches by where the model it holds the place of stands.
    #[must_use]
    pub fn measured_from(&self, mesh: MeshId) -> Option<Vec3> {
        let at = self.stands_in_for(mesh).unwrap_or(mesh);
        self.meshes.get(at.0 as usize).map(|m| m.center)
    }

    /// `mesh` and the coarser meshes it degrades to, in order.
    #[must_use]
    pub fn lod_chain(&self, mesh: MeshId) -> Vec<MeshId> {
        let mut out = vec![mesh];
        let mut at = mesh.0;
        for _ in 0..LOD_STEPS {
            let Some(m) = self.meshes.get(at as usize) else {
                break;
            };
            if m.lod_next >= LOD_NOTHING || out.contains(&MeshId(m.lod_next)) {
                break;
            }
            at = m.lod_next;
            out.push(MeshId(at));
        }
        out
    }

    /// Takes every instance, the ground's cells and the rooms' cut volumes out, keeping the meshes:
    /// the world is placed again from nothing (somewhere else) and finds its meshes loaded.
    pub fn clear_world(&mut self) {
        self.placed.clear();
        self.static_epoch += 1;
        self.dynamic.clear();
        self.free_static.clear();
        self.free_dynamic.clear();
        self.alive = 0;
        self.buckets.clear();
        self.ground.clear();
        self.translucent.clear();
        self.faded.clear();
        self.picked_only.clear();
        self.ground_instances.clear();
        self.ground_dirty = false;
        for (c, at) in self.chain_count.iter_mut().zip(&mut self.unused_since) {
            if *c > 0 {
                *at = self.use_clock;
            }
            *c = 0;
        }
        self.use_clock += 1;
        self.recount = false;
        self.dirty = true;
        self.instances_written = 0;
        self.stale.clear();
        self.stale_dynamic = None;
        self.moved.clear();
        self.terrain_cells.reset();
        self.cuts.reset();
        self.cut_lists.reset();
        self.terrain_used = 0;
    }

    /// Where the dynamic region starts in the instance pool.
    #[must_use]
    pub fn dynamic_base(&self) -> u32 {
        u32::try_from(self.instances.capacity() - self.sizes.dynamic_instances).unwrap_or(0)
    }

    /// Static instances refused so far for want of room.
    #[must_use]
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// How many more static instances the pool holds.
    #[must_use]
    pub fn static_room(&self) -> u32 {
        let used = u32::try_from(self.placed.len() - self.free_static.len()).unwrap_or(u32::MAX);
        self.dynamic_base().saturating_sub(used)
    }

    /// Places a static instance; its slot, which is its id for life.
    ///
    /// # Errors
    /// The static part of the instance pool is full.
    pub fn add_instance(&mut self, instance: Instance) -> Result<u32, EngineError> {
        let id = if let Some(id) = self.free_static.pop() {
            self.placed[id as usize] = Some(instance);
            self.stale.push(id);
            id
        } else {
            if self.placed.len() as u64 >= u64::from(self.dynamic_base()) {
                self.refused += 1;
                return Err(EngineError::PoolFull("instance pool", 1));
            }
            self.placed.push(Some(instance));
            u32::try_from(self.placed.len() - 1).unwrap_or(u32::MAX)
        };
        self.alive += 1;
        self.static_epoch += 1;
        self.count_in(id, instance.mesh);
        self.note_fade(id, instance.cell);
        Ok(id)
    }

    /// Counts a placed instance into its chain's meshes and the translucent and ground sets.
    fn count_in(&mut self, id: u32, mesh: MeshId) {
        let mut translucent = false;
        for m in self.lod_chain(mesh) {
            let k = m.0 as usize;
            let Some(c) = self.chain_count.get_mut(k) else {
                continue;
            };
            *c += 1;
            if *c > self.capacity[k] {
                self.dirty = true;
            }
            translucent |= self.meshes[k].draws.iter().any(|d| !d.pipeline.deferred());
        }
        if translucent {
            self.translucent.insert(id);
        }
        if self.draws_ground(mesh) {
            self.ground_instances.insert(id);
            self.ground_dirty = true;
        }
    }

    /// Leaves the translucent instance of `only` among a body's `parts` out of the view, where a
    /// click still finds it; the others are seen again.
    pub fn pick_only(&mut self, parts: &[Option<u32>], only: Option<usize>) {
        if only.is_none() && self.picked_only.is_empty() {
            return;
        }
        for (k, i) in parts.iter().enumerate() {
            let Some(i) = *i else { continue };
            if only == Some(k) {
                self.picked_only.insert(i);
            } else {
                self.picked_only.remove(&i);
            }
        }
    }

    /// Whether instance `i` is left out of the view for clicks alone ([`Self::pick_only`]).
    #[must_use]
    pub fn is_pick_only(&self, i: u32) -> bool {
        self.picked_only.contains(&i)
    }

    /// Counts a removed instance out again.
    fn count_out(&mut self, id: u32, mesh: MeshId) {
        self.picked_only.remove(&id);
        for m in self.lod_chain(mesh) {
            if let Some(c) = self.chain_count.get_mut(m.0 as usize) {
                *c = c.saturating_sub(1);
                if *c == 0 {
                    self.unused_since[m.0 as usize] = self.use_clock;
                }
            }
        }
        self.use_clock += 1;
        self.translucent.remove(&id);
        if self.ground_instances.remove(&id) {
            self.ground_dirty = true;
        }
    }

    fn draws_ground(&self, mesh: MeshId) -> bool {
        self.meshes
            .get(mesh.0 as usize)
            .is_some_and(|m| m.draws.iter().any(|d| d.pipeline == PipelineKind::Terrain))
    }

    /// Places an instance in the dynamic region, for one that moves every frame; its slot.
    ///
    /// # Errors
    /// The dynamic region is full.
    pub fn add_dynamic(&mut self, instance: Instance) -> Result<u32, EngineError> {
        let k = if let Some(k) = self.free_dynamic.pop() {
            self.dynamic[k as usize] = Some(instance);
            k
        } else {
            if self.dynamic.len() as u64 >= self.sizes.dynamic_instances {
                return Err(EngineError::PoolFull("dynamic instances", 1));
            }
            self.dynamic.push(Some(instance));
            u32::try_from(self.dynamic.len() - 1).unwrap_or(u32::MAX)
        };
        self.alive += 1;
        let id = self.dynamic_base() + k;
        self.count_in(id, instance.mesh);
        self.note_fade(id, instance.cell);
        self.stale_id(id);
        Ok(id)
    }

    fn slot_mut(&mut self, id: u32) -> Option<&mut Option<Instance>> {
        let base = self.dynamic_base();
        if id >= base {
            self.dynamic.get_mut((id - base) as usize)
        } else {
            self.placed.get_mut(id as usize)
        }
    }

    /// The instance in slot `id`.
    #[must_use]
    pub fn instance(&self, id: u32) -> Option<&Instance> {
        let base = self.dynamic_base();
        if id >= base {
            self.dynamic.get((id - base) as usize)?.as_ref()
        } else {
            self.placed.get(id as usize)?.as_ref()
        }
    }

    /// Marks slot `id` to be written at the next upload.
    fn stale_id(&mut self, id: u32) {
        let base = self.dynamic_base();
        if id >= base {
            let k = id - base;
            self.stale_dynamic = Some(match self.stale_dynamic {
                Some((lo, hi)) => (lo.min(k), hi.max(k + 1)),
                None => (k, k + 1),
            });
        } else if (id as usize) < self.instances_written {
            self.stale.push(id);
        }
    }

    /// Moves instance `id` to `transform`. The transform it was drawn with last frame stays its
    /// previous one until this frame is drawn, however often it moves before then.
    pub fn set_transform(&mut self, id: u32, transform: Affine3A) {
        let Some(Some(inst)) = self.slot_mut(id) else {
            return;
        };
        if inst.transform == transform {
            return;
        }
        let first = inst.previous == inst.transform;
        inst.transform = transform;
        if first {
            self.moved.push(id);
        }
        if id < self.dynamic_base() {
            self.static_epoch += 1;
        }
        self.stale_id(id);
    }

    /// Moves instance `id` into cell slot `cell` (the outdoors' or a room's).
    pub fn set_cell(&mut self, id: u32, cell: u32) {
        let Some(Some(inst)) = self.slot_mut(id) else {
            return;
        };
        if inst.cell == cell {
            return;
        }
        inst.cell = cell;
        self.note_fade(id, cell);
        self.stale_id(id);
    }

    /// Marks `material` as one whose pictures scroll ([`DRAW_SCROLLS`]).
    pub fn mark_scrolling(&mut self, material: u32) {
        self.scrolling.insert(material);
    }

    /// A visible entry's material word for `material`, marked where its pictures scroll.
    fn entry_word(&self, material: u32) -> u32 {
        if self.scrolling.contains(&material) {
            material | DRAW_SCROLLS
        } else {
            material
        }
    }

    /// Sets instance `id`'s sway word (an appearing object's share left out,
    /// [`crate::appear::sway_word`]).
    pub fn set_sway(&mut self, id: u32, sway: u32) {
        let Some(Some(inst)) = self.slot_mut(id) else {
            return;
        };
        if inst.sway == sway {
            return;
        }
        inst.sway = sway;
        self.stale_id(id);
    }

    /// Keeps instance `id` in the faded set while its cell word `cell` fades it.
    fn note_fade(&mut self, id: u32, cell: u32) {
        if cell & !CELL_BITS == 0 {
            self.faded.remove(&id);
        } else {
            self.faded.insert(id);
        }
    }

    /// Takes instance `id` out of the scene; its slot is written dead and reused.
    pub fn remove_instance(&mut self, id: u32) {
        let base = self.dynamic_base();
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let Some(gone) = slot.take() else {
            return;
        };
        if id >= base {
            self.free_dynamic.push(id - base);
        } else {
            self.free_static.push(id);
            self.static_epoch += 1;
        }
        self.alive -= 1;
        self.count_out(id, gone.mesh);
        self.faded.remove(&id);
        self.stale_id(id);
    }

    /// Every live instance with its slot.
    pub fn instances(&self) -> impl Iterator<Item = (u32, &Instance)> {
        let base = self.dynamic_base();
        let id = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
        self.placed
            .iter()
            .enumerate()
            .filter_map(move |(i, s)| Some((id(i), s.as_ref()?)))
            .chain(
                self.dynamic
                    .iter()
                    .enumerate()
                    .filter_map(move |(k, s)| Some((base + id(k), s.as_ref()?))),
            )
    }

    /// The instances in the dynamic region with their slots, in slot order.
    pub fn dynamic_instances(&self) -> impl Iterator<Item = (u32, &Instance)> {
        let base = self.dynamic_base();
        self.dynamic
            .iter()
            .enumerate()
            .filter_map(move |(k, s)| Some((base + u32::try_from(k).ok()?, s.as_ref()?)))
    }

    /// Changes whenever a static instance is placed, moved or taken out.
    #[must_use]
    pub fn static_epoch(&self) -> u64 {
        self.static_epoch
    }

    /// Writes a cell volume's words (see [`crate::cells::Volume::write`]); its first word's
    /// index.
    ///
    /// # Errors
    /// The cut pool is full.
    pub fn add_cut_volume(&mut self, gpu: &Gpu, words: &[[f32; 4]]) -> Result<u32, EngineError> {
        let first = self.cuts.alloc(words.len() as u64)?;
        let bytes: Vec<u8> = words
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        self.cuts.write(&gpu.queue, first, &bytes);
        Ok(u32::try_from(first).unwrap_or(0))
    }

    /// Writes one terrain cell's list of cut volumes; the first entry's index.
    ///
    /// # Errors
    /// The list pool is full.
    pub fn add_cut_list(&mut self, gpu: &Gpu, list: &[u32]) -> Result<u32, EngineError> {
        let first = self.cut_lists.alloc(list.len() as u64)?;
        let bytes: Vec<u8> = list.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.cut_lists.write(&gpu.queue, first, &bytes);
        Ok(u32::try_from(first).unwrap_or(0))
    }

    /// Writes this frame's cell rectangles, slot by slot.
    pub fn write_cell_rects(&self, queue: &wgpu::Queue, rects: &[crate::cells::Rect]) {
        let n = rects
            .len()
            .min(usize::try_from(self.sizes.cells).unwrap_or(0));
        let bytes: Vec<u8> = rects[..n]
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        if !bytes.is_empty() {
            queue.write_buffer(&self.cell_rects, 0, &bytes);
        }
    }

    /// Writes terrain cell records; the first one's index.
    ///
    /// # Errors
    /// The terrain cell pool is full.
    pub fn add_terrain_cells(&mut self, gpu: &Gpu, bytes: &[u8]) -> Result<u32, EngineError> {
        let n = bytes.len() as u64 / crate::terrain::CELL_RECORD_SIZE;
        let first = self.terrain_cells.alloc(n)?;
        self.terrain_cells.write(&gpu.queue, first, bytes);
        self.terrain_used += n;
        Ok(u32::try_from(first).unwrap_or(0))
    }

    /// Frees `count` terrain cell records from `first`.
    pub fn free_terrain_cells(&mut self, first: u32, count: u64) {
        self.terrain_cells.free(u64::from(first), count);
        self.terrain_used = self.terrain_used.saturating_sub(count);
    }

    #[must_use]
    pub fn mesh(&self, id: MeshId) -> Option<&Mesh> {
        self.meshes.get(id.0 as usize)
    }

    /// Live instances.
    #[must_use]
    pub fn instance_count(&self) -> u32 {
        u32::try_from(self.alive).unwrap_or(u32::MAX)
    }

    /// The slots the cull pass walks.
    #[must_use]
    pub fn cull_range(&self) -> CullRange {
        CullRange {
            static_count: u32::try_from(self.placed.len()).unwrap_or(u32::MAX),
            dynamic_base: self.dynamic_base(),
            dynamic_count: u32::try_from(self.dynamic.len()).unwrap_or(u32::MAX),
        }
    }

    /// The buckets, grouped by pipeline in [`PipelineKind::ALL`]'s order.
    #[must_use]
    pub fn buckets(&self) -> &[Bucket] {
        &self.buckets
    }

    /// This frame's translucent and additive draws, farthest object first: each object in the
    /// frustum and its cell's rectangle, at the degrade level its distance asks for
    /// (`lod_scale` as the cull pass has it), its draws in mesh order. Each is `(instance, draw,
    /// distance)`, the draw's material word carrying its level's billboard mode above
    /// [`BILLBOARD_SHIFT`].
    #[must_use]
    pub fn sorted_translucent(
        &self,
        eye: Vec3,
        planes: &[glam::Vec4],
        rects: &[crate::cells::Rect],
        view_proj: &glam::Mat4,
        lod_scale: f32,
    ) -> Vec<(u32, Draw, f32)> {
        let mut objects: Vec<(f32, u32, MeshId)> = self
            .translucent
            .iter()
            .filter_map(|&i| {
                let (d, mesh) = self.drawn_level(i, eye, planes, rects, view_proj, lod_scale)?;
                Some((d, i, mesh))
            })
            .collect();
        objects.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = Vec::new();
        for (far, i, mesh) in objects {
            if let Some(m) = self.meshes.get(mesh.0 as usize) {
                let turn = m.billboard << BILLBOARD_SHIFT;
                out.extend(m.draws.iter().filter(|d| !d.pipeline.deferred()).map(|d| {
                    let draw = Draw {
                        material: self.entry_word(d.material) | turn,
                        ..*d
                    };
                    (i, draw, far)
                }));
            }
            if out.len() as u64 >= SORTED_ENTRIES {
                out.truncate(usize::try_from(SORTED_ENTRIES).unwrap_or(0));
                break;
            }
        }
        out
    }

    /// Whether any dynamic instance of `object` is in view this frame and draws something there,
    /// as [`Self::drawn_level`] tests it.
    #[must_use]
    pub fn object_drawn(
        &self,
        object: u32,
        eye: Vec3,
        planes: &[glam::Vec4],
        rects: &[crate::cells::Rect],
        view_proj: &glam::Mat4,
        lod_scale: f32,
    ) -> bool {
        let base = self.dynamic_base();
        self.dynamic.iter().enumerate().any(|(k, inst)| {
            inst.as_ref().is_some_and(|i| i.object == object)
                && u32::try_from(k).is_ok_and(|k| {
                    self.drawn_level(base + k, eye, planes, rects, view_proj, lod_scale)
                        .is_some()
                })
        })
    }

    /// The level instance `i` draws this frame and its distance, `None` where it is out of view
    /// or its chain draws nothing there.
    fn drawn_level(
        &self,
        i: u32,
        eye: Vec3,
        planes: &[glam::Vec4],
        rects: &[crate::cells::Rect],
        view_proj: &glam::Mat4,
        lod_scale: f32,
    ) -> Option<(f32, MeshId)> {
        let inst = self.instance(i)?;
        let own = self.measured_from(inst.mesh)?;
        let m = inst.transform.matrix3;
        let scale = m
            .x_axis
            .length()
            .max(m.y_axis.length())
            .max(m.z_axis.length());
        let (base_center, base_radius) = self.chain_sphere(inst.mesh);
        let center = inst.transform.transform_point3(base_center);
        let radius = base_radius * scale;
        if planes
            .iter()
            .any(|p| p.truncate().dot(center) + p.w < -radius)
        {
            return None;
        }
        let rect = rects
            .get((inst.cell & CELL_BITS) as usize)
            .copied()
            .unwrap_or(crate::cells::FULL);
        if crate::cells::is_empty(&rect) || outside_rect(&rect, view_proj, center, radius) {
            return None;
        }
        // Its distance from its own centre, as the cull pass measures it.
        let d = inst.transform.transform_point3(own).distance(eye);
        let mut mesh = inst.mesh;
        let measured = d / m.z_axis.length().max(1e-3) * lod_scale;
        for _ in 0..LOD_STEPS {
            let Some(level) = self.meshes.get(mesh.0 as usize) else {
                break;
            };
            let next = self.view_next(level);
            if next == LOD_NONE || measured < level.lod_switch {
                break;
            }
            if next == LOD_NOTHING {
                return None;
            }
            mesh = MeshId(next);
        }
        Some((d, mesh))
    }

    /// This frame's faded objects' own (G-buffer) draws, which the cull pass leaves out: each
    /// instance's draw with the material it draws by, grouped by draw so like parts go out as one
    /// instanced draw. Only each pixel's nearest faded surface is drawn, so their order is free.
    #[must_use]
    pub fn sorted_faded(
        &self,
        eye: Vec3,
        planes: &[glam::Vec4],
        rects: &[crate::cells::Rect],
        view_proj: &glam::Mat4,
        lod_scale: f32,
        room: usize,
    ) -> Vec<(u32, Draw)> {
        let mut out: Vec<(u32, Draw)> = Vec::new();
        for &i in &self.faded {
            let Some((_, mesh)) = self.drawn_level(i, eye, planes, rects, view_proj, lod_scale)
            else {
                continue;
            };
            if let Some(m) = self.meshes.get(mesh.0 as usize) {
                let turn = m.billboard << BILLBOARD_SHIFT;
                out.extend(m.draws.iter().filter(|d| d.pipeline.faded()).map(|d| {
                    let draw = Draw {
                        material: self.entry_word(d.material) | turn,
                        ..*d
                    };
                    (i, draw)
                }));
            }
        }
        out.sort_by_key(|(_, d)| (d.pipeline, d.first_index, d.index_count));
        out.truncate(room);
        out
    }

    /// Where the sorted translucent entries start in the visible list.
    #[must_use]
    pub fn sorted_base(&self) -> u32 {
        u32::try_from(self.sizes.visible - SORTED_ENTRIES).unwrap_or(0)
    }

    /// The ground's draws, each with its own instance (the depth prepass draws them directly).
    #[must_use]
    pub fn ground(&self) -> &[GroundDraw] {
        &self.ground
    }

    /// After a frame is drawn: what moved in it now has that frame's transform as its previous
    /// one, so it draws still unless it moves again.
    pub fn settle(&mut self) {
        for id in std::mem::take(&mut self.moved) {
            if let Some(Some(inst)) = self.slot_mut(id) {
                inst.previous = inst.transform;
                self.stale_id(id);
            }
        }
    }

    fn write_instances(&mut self, queue: &wgpu::Queue) {
        // Rewritten static slots, in runs.
        let mut stale = std::mem::take(&mut self.stale);
        stale.sort_unstable();
        stale.dedup();
        let mut bytes = Vec::new();
        for (first, last) in runs(&stale) {
            bytes.clear();
            for i in first..=last {
                write_slot(
                    self.placed.get(i as usize).and_then(Option::as_ref),
                    &mut bytes,
                );
            }
            self.instances.write(queue, u64::from(first), &bytes);
        }
        self.fit_still();
        self.note_stale(&stale);
        // New static slots.
        if self.instances_written < self.placed.len() {
            let mut bytes = Vec::with_capacity((self.placed.len() - self.instances_written) * 112);
            for s in &self.placed[self.instances_written..] {
                write_slot(s.as_ref(), &mut bytes);
            }
            self.instances
                .write(queue, self.instances_written as u64, &bytes);
            self.note_still(self.instances_written, self.placed.len());
            self.instances_written = self.placed.len();
        }
        // The dynamic region's changed span, in one write.
        if let Some((lo, hi)) = self.stale_dynamic.take() {
            self.note_moving(lo as usize, hi as usize);
            let mut bytes = Vec::with_capacity((hi - lo) as usize * 112);
            for k in lo..hi {
                write_slot(
                    self.dynamic.get(k as usize).and_then(Option::as_ref),
                    &mut bytes,
                );
            }
            self.instances
                .write(queue, u64::from(self.dynamic_base() + lo), &bytes);
        }
    }

    /// Uploads new instances and, when the instance set or the meshes changed, the bucket layout.
    ///
    /// # Errors
    /// More buckets or visible entries than the pools hold.
    pub fn upload(&mut self, gpu: &Gpu) -> Result<(), EngineError> {
        self.write_instances(&gpu.queue);
        if self.recount {
            self.count_all();
        }
        if self.ground_dirty {
            self.ground_dirty = false;
            self.ground = self
                .ground_instances
                .iter()
                .filter_map(|&i| Some((i, self.meshes.get(self.instance(i)?.mesh.0 as usize)?)))
                .flat_map(|(i, m)| {
                    m.draws
                        .iter()
                        .filter(|d| d.pipeline == PipelineKind::Terrain)
                        .map(move |d| GroundDraw {
                            first_index: d.first_index,
                            index_count: d.index_count,
                            instance: i,
                        })
                })
                .collect();
        }
        if !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        // Every mesh of an instance's chain may draw it; each mesh's share has room to grow, so
        // a few more instances lay nothing out again. Past the list's room, the exact counts.
        let roomy = |c: u32| if c == 0 { 0 } else { (c + c / 2).max(8) };
        let total: u64 = self
            .chain_count
            .iter()
            .zip(&self.meshes)
            .map(|(&c, m)| u64::from(roomy(c)) * m.draws.len() as u64)
            .sum();
        let room = total + SORTED_ENTRIES <= self.sizes.visible;
        for (k, c) in self.capacity.iter_mut().enumerate() {
            let n = self.chain_count[k];
            *c = if room { roomy(n) } else { n };
        }
        let mut buckets: Vec<Bucket> = Vec::new();
        for (m, mesh) in self.meshes.iter().enumerate() {
            if self.capacity[m] == 0 || !mesh.live {
                continue;
            }
            for d in &mesh.draws {
                buckets.push(Bucket {
                    mesh: MeshId(u32::try_from(m).unwrap_or(0)),
                    draw: *d,
                    list_base: 0,
                    capacity: self.capacity[m],
                });
            }
        }
        buckets.sort_by_key(|b| (b.draw.pipeline, b.mesh));
        if buckets.len() as u64 > self.sizes.buckets {
            return Err(EngineError::PoolFull("bucket", buckets.len() as u64));
        }
        let mut base = 0u64;
        for b in &mut buckets {
            b.list_base = u32::try_from(base).unwrap_or(u32::MAX);
            base += u64::from(b.capacity);
        }
        if base + SORTED_ENTRIES > self.sizes.visible {
            // The exact counts, as a last resort.
            let mut base = 0u64;
            for b in &mut buckets {
                b.capacity = self.chain_count[b.mesh.0 as usize];
                b.list_base = u32::try_from(base).unwrap_or(u32::MAX);
                base += u64::from(b.capacity);
            }
            for (k, c) in self.capacity.iter_mut().enumerate() {
                *c = self.chain_count[k];
            }
            if base + SORTED_ENTRIES > self.sizes.visible {
                return Err(EngineError::PoolFull("visible list", base + SORTED_ENTRIES));
            }
        }
        self.layouts += 1;
        // Each mesh's buckets, contiguous in `mesh_buckets`.
        let mut by_mesh: Vec<Vec<u32>> = vec![Vec::new(); self.meshes.len()];
        for (k, b) in buckets.iter().enumerate() {
            by_mesh[b.mesh.0 as usize].push(u32::try_from(k).unwrap_or(0));
        }
        let mut mesh_bytes =
            Vec::with_capacity(self.meshes.len() * usize::try_from(MESH_INFO_SIZE).unwrap_or(48));
        let mut list = Vec::new();
        let mut caster_meshes = Vec::with_capacity(self.meshes.len());
        for (m, mesh) in self.meshes.iter().enumerate() {
            let first = u32::try_from(list.len()).unwrap_or(0);
            list.extend_from_slice(&by_mesh[m]);
            #[allow(clippy::cast_possible_truncation)] // a mesh's slot
            let (center, radius) = self.chain_sphere(MeshId(m as u32));
            for v in [center.x, center.y, center.z, radius] {
                mesh_bytes.extend_from_slice(&v.to_le_bytes());
            }
            // The bucket count, with the billboard mode in its top byte.
            let count = u32::try_from(by_mesh[m].len()).unwrap_or(0) | (mesh.billboard << 24);
            for v in [first, count, mesh.lod_next, mesh.lod_switch.to_bits()] {
                mesh_bytes.extend_from_slice(&v.to_le_bytes());
            }
            // Where its distance is measured from beside the edge ([`Self::measured_from`]).
            #[allow(clippy::cast_possible_truncation)] // a mesh's slot
            let own = self.measured_from(MeshId(m as u32)).unwrap_or(mesh.center);
            caster_meshes.push(CasterMesh {
                center,
                radius,
                own,
                next: mesh.lod_next,
                switch: mesh.lod_switch,
                shadow_shape: mesh.billboard == SHADOW_MODE,
            });
            // A negative edge gives way at its switch, with no crossfade: a stand-in's.
            #[allow(clippy::cast_possible_truncation)] // a mesh's slot
            let edge = if self.hard_switches || self.stands_in_for(MeshId(m as u32)).is_some() {
                -1.0
            } else {
                mesh.edge
            };
            for v in [edge, own.x, own.y, own.z] {
                mesh_bytes.extend_from_slice(&v.to_le_bytes());
            }
        }
        let q = &gpu.queue;
        q.write_buffer(&self.mesh_table, 0, &mesh_bytes);
        let list_bytes: Vec<u8> = list.iter().flat_map(|v| v.to_le_bytes()).collect();
        if !list_bytes.is_empty() {
            q.write_buffer(&self.mesh_buckets, 0, &list_bytes);
        }
        let mut table = Vec::with_capacity(buckets.len() * 8);
        let mut args = Vec::with_capacity(buckets.len() * 20);
        for b in &buckets {
            for v in [b.list_base, self.entry_word(b.draw.material)] {
                table.extend_from_slice(&v.to_le_bytes());
            }
            for v in [b.draw.index_count, 0, b.draw.first_index, 0, b.list_base] {
                args.extend_from_slice(&v.to_le_bytes());
            }
        }
        if !table.is_empty() {
            q.write_buffer(&self.bucket_table, 0, &table);
            q.write_buffer(&self.args_template, 0, &args);
            // Each cascade (and the shelter map) draws from its own list, past the frame's.
            let mut shadow = Vec::with_capacity(args.len() * 4);
            for c in 1..=SHADOW_LISTS {
                let offset = u32::try_from(self.sizes.visible * c).unwrap_or(u32::MAX);
                for b in &buckets {
                    for v in [
                        b.draw.index_count,
                        0,
                        b.draw.first_index,
                        0,
                        b.list_base + offset,
                    ] {
                        shadow.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
            q.write_buffer(&self.shadow_args_template, 0, &shadow);
        }
        self.buckets = buckets;
        self.caster_meshes = caster_meshes;
        self.note_still(0, self.placed.len());
        self.note_moving(0, self.dynamic.len());
        Ok(())
    }

    /// Per mesh, the cascades of `tests` (a bit each) some instance may be drawn into as that mesh.
    /// Errs toward marking: a mesh unmarked for a cascade has an empty draw there, whatever
    /// the cull pass finds, and a cascade without a test is marked throughout. `finer` is the most
    /// the pixel limit brings a switch nearer by.
    pub fn casters(
        &self,
        tests: &[CasterTest],
        eye: Vec3,
        lod_scale: f32,
        finer: f32,
        marks: &mut Vec<u8>,
    ) {
        let untested = tests.iter().fold(u8::MAX, |m, t| m & !(1 << t.cascade));
        marks.clear();
        marks.resize(self.meshes.len(), untested);
        let mut test = |caster: &Caster, t: &CasterTest| {
            if caster.mesh as usize >= self.caster_meshes.len() {
                marks.fill(u8::MAX);
                return;
            }
            if t.reached(caster.center, caster.radius, eye) {
                let d = caster.own.distance(eye) * caster.nearer * lod_scale;
                mark_levels(&self.caster_meshes, caster.mesh, d, t, finer, marks);
            }
        };
        for (group, &(mid, round)) in self.still.chunks(CASTER_GROUP).zip(&self.groups) {
            // What misses the sphere round them all, each of them misses.
            for t in tests.iter().filter(|t| t.reached(mid, round, eye)) {
                for caster in group {
                    test(caster, t);
                }
            }
        }
        for caster in &self.moving {
            for t in tests {
                test(caster, t);
            }
        }
    }

    /// Takes static slot `k` into [`Self::still`] again.
    fn note_slot(&mut self, k: usize) {
        self.still[k] = self.placed[k]
            .as_ref()
            .and_then(|i| self.caster(i))
            .unwrap_or(NO_CASTER);
    }

    /// Fits group `g`'s sphere to its casters again.
    fn note_group(&mut self, g: usize) {
        let all = &self.still[g * CASTER_GROUP..];
        self.groups[g] = round_all(&all[..all.len().min(CASTER_GROUP)]);
    }

    /// Takes the static slots `from..to` into [`Self::still`] again.
    fn note_still(&mut self, from: usize, to: usize) {
        for k in from..to.min(self.placed.len()) {
            self.note_slot(k);
        }
        for g in from / CASTER_GROUP..to.div_ceil(CASTER_GROUP).min(self.groups.len()) {
            self.note_group(g);
        }
    }

    /// The same for `slots`, in order: a group once, however many of its casters moved.
    fn note_stale(&mut self, slots: &[u32]) {
        let group = |k: u32| k as usize / CASTER_GROUP;
        let held = self.still.len();
        for same in slots.chunk_by(|a, b| group(*a) == group(*b)) {
            for &k in same.iter().filter(|k| (**k as usize) < held) {
                self.note_slot(k as usize);
            }
            if group(same[0]) < self.groups.len() {
                self.note_group(group(same[0]));
            }
        }
    }

    /// Takes the dynamic slots `from..to` into [`Self::moving`] again.
    fn note_moving(&mut self, from: usize, to: usize) {
        self.moving.resize(self.dynamic.len(), NO_CASTER);
        for k in from..to.min(self.dynamic.len()) {
            self.moving[k] = self.dynamic[k]
                .as_ref()
                .and_then(|i| self.caster(i))
                .unwrap_or(NO_CASTER);
        }
    }

    /// Fits [`Self::still`] to the static slots.
    fn fit_still(&mut self) {
        self.still.resize(self.placed.len(), NO_CASTER);
        self.groups
            .resize(self.placed.len().div_ceil(CASTER_GROUP), (Vec3::ZERO, -1.0));
    }

    /// Instance `inst` as a caster; `None` in the rooms, where nothing casts the sun's shadow.
    fn caster(&self, inst: &Instance) -> Option<Caster> {
        if inst.cell & CELL_BITS != 0 {
            return None;
        }
        let Some(mesh) = self.caster_meshes.get(inst.mesh.0 as usize) else {
            // Not in the cull pass's table yet: keeps every draw.
            return Some(Caster {
                center: Vec3::ZERO,
                radius: f32::MAX,
                own: Vec3::ZERO,
                nearer: 0.0,
                mesh: u32::MAX,
            });
        };
        let m = inst.transform.matrix3;
        let z = m.z_axis.length();
        let scale = m.x_axis.length().max(m.y_axis.length()).max(z);
        Some(Caster {
            center: inst.transform.transform_point3(mesh.center),
            // Room for the two processors' rounding.
            radius: mesh.radius * scale * 1.001 + 0.05,
            own: inst.transform.transform_point3(mesh.own),
            nearer: 1.0 / z.max(1e-3),
            mesh: inst.mesh.0,
        })
    }

    /// Of the cascades' draws, how many `marks` ([`Self::casters`]) leaves out, and how many of
    /// those the last frame's cull filled all the same: none, if it is right. Reads back (blocking).
    #[must_use]
    pub fn left_out(&self, gpu: &Gpu, marks: &[u8]) -> (usize, usize) {
        let one = self.buckets.len() as u64 * ARGS_SIZE;
        let (mut out, mut filled) = (0, 0);
        for c in 0..crate::shadows::CASCADES {
            let bytes = gpu.read_buffer(&self.shadow_args, c as u64 * one, one);
            for (b, a) in self.buckets.iter().zip(bytes.as_chunks::<20>().0) {
                let kind = b.draw.pipeline;
                let cast = kind.deferred() || kind == PipelineKind::Ice;
                let mark = marks.get(b.mesh.0 as usize);
                if cast && mark.is_some_and(|m| m >> c & 1 == 0) {
                    out += 1;
                    filled += usize::from(a[4..8] != [0; 4]);
                }
            }
        }
        (out, filled)
    }

    /// Counts every instance again: after a degrade link changed under placed instances.
    fn count_all(&mut self) {
        self.recount = false;
        self.chain_count.iter_mut().for_each(|c| *c = 0);
        self.translucent.clear();
        self.ground_instances.clear();
        let all: Vec<(u32, MeshId)> = self.instances().map(|(i, inst)| (i, inst.mesh)).collect();
        for (i, mesh) in all {
            self.count_in(i, mesh);
        }
        self.ground_dirty = true;
        self.dirty = true;
    }

    /// Moves everything placed by `delta` (render space's origin moved the other way): every
    /// instance, now and last frame, written again at the next upload.
    pub fn translate(&mut self, delta: Vec3) {
        self.static_epoch += 1;
        let d = glam::Vec3A::from(delta);
        for inst in self
            .placed
            .iter_mut()
            .chain(self.dynamic.iter_mut())
            .flatten()
        {
            inst.transform.translation += d;
            inst.previous.translation += d;
        }
        self.instances_written = 0;
        self.stale.clear();
        if !self.dynamic.is_empty() {
            self.stale_dynamic = Some((0, u32::try_from(self.dynamic.len()).unwrap_or(0)));
        }
    }

    /// Times the bucket layout was made, for the tests and the report.
    #[must_use]
    pub fn layouts(&self) -> u64 {
        self.layouts
    }

    /// What the scene holds.
    #[must_use]
    pub fn counts(&self) -> SceneCounts {
        let triangles = self
            .instances()
            .filter_map(|(_, i)| self.meshes.get(i.mesh.0 as usize))
            .map(|m| {
                m.draws
                    .iter()
                    .map(|d| u64::from(d.index_count / 3))
                    .sum::<u64>()
            })
            .sum();
        SceneCounts {
            meshes: self.meshes.iter().filter(|m| m.live).count(),
            instances: self.alive,
            buckets: self.buckets.len(),
            triangles,
            vertices_used: self.vertices.used(),
            indices_used: self.indices.used(),
            visible_entries: self.buckets.iter().map(|b| u64::from(b.capacity)).sum(),
        }
    }

    /// The pool sizes in bytes, by name.
    #[must_use]
    pub fn pool_bytes(&self) -> Vec<(&'static str, u64)> {
        vec![
            (self.vertices.name, self.vertices.bytes()),
            (self.indices.name, self.indices.bytes()),
            (self.instances.name, self.instances.bytes()),
            ("visible list", self.sizes.visible * 8),
            (self.terrain_cells.name, self.terrain_cells.bytes()),
            (self.cuts.name, self.cuts.bytes()),
            ("draw arguments", self.sizes.buckets * ARGS_SIZE),
        ]
    }
}

/// Rewritten slots nearer than this go up in one write: a write costs more than the slots between.
const RUN_GAP: u32 = 256;

/// The sorted slots `stale` as the runs (first and last slot) they are written in.
fn runs(stale: &[u32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for &id in stale {
        match out.last_mut() {
            Some((_, last)) if id - *last <= RUN_GAP => *last = id,
            _ => out.push((id, id)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parts of animated scenery, scattered over the slots, go up in a few writes that hold
    /// them all.
    #[test]
    fn scattered_moved_slots_go_up_in_a_few_runs() {
        let stale: Vec<u32> = (0..1_600).map(|k| k * 20).collect();
        assert_eq!(runs(&stale), [(0, 31_980)]);
        let far = 5 + RUN_GAP;
        assert_eq!(
            runs(&[3, 5, far, far + RUN_GAP + 1]),
            [(3, far), (far + RUN_GAP + 1, far + RUN_GAP + 1)]
        );
        assert!(runs(&[]).is_empty());
    }

    /// A body seen from its own eyes is faded out of the view all the way, which leaves its cell
    /// slot and keeps its own deeper fade; nothing asked leaves the word as it was.
    #[test]
    fn a_body_faded_for_the_eyes_keeps_its_cell_and_its_own_deeper_fade() {
        let word = faded(42, 0.0);
        assert_eq!(fade_more(word, 0.0), word);
        let gone = fade_more(word, 1.0);
        assert_eq!(gone & CELL_BITS, 42);
        assert_eq!(
            gone >> 24,
            255,
            "wholly out of the view, its shadow still cast"
        );
        let own = faded(42, 0.8);
        assert_eq!(fade_more(own, 0.3), own, "its own fade is deeper");
        assert!(fade_more(own, 0.9) >> 24 > own >> 24);
    }

    /// The sphere round two holds both, and is the larger where one already holds the other: a
    /// dot far under a fall's curtain is held with it.
    #[test]
    fn a_chains_sphere_holds_every_level() {
        let curtain = (Vec3::new(0.0, 0.0, -130.0), 130.0);
        let dot = (Vec3::new(0.0, 0.0, -400.0), 0.02);
        let (c, r) = enclose(dot.0, dot.1, curtain.0, curtain.1);
        for (p, pr) in [dot, curtain] {
            assert!(c.distance(p) + pr <= r + 1e-3, "{c} {r}");
        }
        assert!((r - 200.01).abs() < 1e-3, "{r}");
        assert_eq!(
            enclose(curtain.0, curtain.1, Vec3::new(0.0, 0.0, -100.0), 1.0),
            curtain
        );
        assert_eq!(
            enclose(Vec3::new(0.0, 0.0, -100.0), 1.0, curtain.0, curtain.1),
            curtain
        );
    }

    /// A sun straight overhead over a cascade ten metres round, its view all it covers.
    fn overhead(coarser: f32) -> CasterTest {
        let side = |n: Vec3, w: f32| n.extend(w);
        CasterTest {
            cascade: 1,
            planes: [
                side(Vec3::X, 10.0),
                side(-Vec3::X, 10.0),
                side(Vec3::Y, 10.0),
                side(-Vec3::Y, 10.0),
                side(Vec3::Z, 100.0),
                side(-Vec3::Z, 100.0),
            ],
            sides: [glam::Vec4::ZERO; 4],
            fall: Vec3::new(0.0, 0.0, -50.0),
            forward: Vec3::Y,
            start: -5.0,
            far: 8.0,
            coarser,
        }
    }

    /// A caster is dropped for a cascade only when it lies wholly outside it or shades nothing in
    /// its slice of the view, and a group is reached wherever one of its casters is.
    #[test]
    fn a_caster_is_dropped_only_where_it_cannot_shade() {
        let t = overhead(1.0);
        let at = |x: f32, y: f32, r: f32| t.reached(Vec3::new(x, y, 0.0), r, Vec3::ZERO);
        assert!(at(0.0, 0.0, 1.0));
        assert!(at(10.5, 0.0, 1.0), "over the side");
        assert!(!at(11.5, 0.0, 1.0), "past the side");
        assert!(
            at(0.0, 8.5, 1.0) && !at(0.0, 9.5, 1.0),
            "past the slice's end"
        );
        assert!(at(0.0, -5.5, 1.0) && !at(0.0, -6.5, 1.0), "before it");
        let caster = |x: f32| Caster {
            center: Vec3::new(x, 0.0, 0.0),
            radius: 1.0,
            own: Vec3::ZERO,
            nearer: 1.0,
            mesh: 0,
        };
        let (mid, round) = round_all(&[caster(10.5), NO_CASTER, caster(40.0)]);
        assert!(t.reached(mid, round, Vec3::ZERO));
        assert!(
            mid.x - round <= 9.5 && mid.x + round >= 41.0,
            "{mid} {round}"
        );
        let (mid, round) = round_all(&[NO_CASTER, NO_CASTER]);
        assert!(
            !t.reached(mid, round, Vec3::ZERO),
            "nothing is never reached"
        );
    }

    /// Every level the cull may draw at a distance is marked, both of a crossfade, and no other.
    #[test]
    fn the_levels_a_distance_may_draw_are_marked() {
        let level = |next: u32| CasterMesh {
            center: Vec3::ZERO,
            radius: 1.0,
            own: Vec3::ZERO,
            next,
            switch: 100.0,
            shadow_shape: false,
        };
        let far = CasterMesh {
            switch: 300.0,
            ..level(LOD_NONE)
        };
        let marked = |meshes: &[CasterMesh], d: f32, coarser: f32| {
            let mut marks = vec![0; meshes.len()];
            mark_levels(meshes, 0, d, &overhead(coarser), 1.0, &mut marks);
            marks
        };
        let two = [level(1), far];
        assert_eq!(marked(&two, 50.0, 1.0), [2, 0]);
        assert_eq!(marked(&two, 90.0, 1.0), [2, 2], "crossfading");
        assert_eq!(marked(&two, 150.0, 1.0), [0, 2]);
        assert_eq!(marked(&two, 50.0, 3.0), [2, 2], "a coarser cascade");
        assert_eq!(
            marked(&two, f32::NAN, 1.0),
            [2, 2],
            "not a number keeps all"
        );
        let gone = [level(LOD_NOTHING)];
        assert_eq!(marked(&gone, 50.0, 1.0), [2]);
        assert_eq!(marked(&gone, 150.0, 1.0), [0], "past where it is drawn");
    }
}
