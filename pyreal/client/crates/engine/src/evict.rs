//! Freeing what nothing draws any more: meshes, materials and textures loaded on a journey and
//! left behind with the blocks that placed them.
//!
//! A pass marks what is drawn (every instance's mesh, its degrade chain and the mesh a variant
//! shares its ranges with; the pinned meshes and the particles' pictures; the placed ground's
//! meshes, drawn or still waiting for its square; their materials and the pinned ones; those
//! materials' textures and faces' maps, the ground's pictures and their companions), and frees
//! the rest: pool ranges back to their allocators (merged with their free neighbours), mesh,
//! material and texture slots to their free lists, and the loader's caches of them, so a place
//! visited again loads them again. It runs when the pools pass their [`Budget`]: [`evict_oldest`]
//! frees what has been unused longest first, until the pools are back under [`EVICT_TO`] of it.

use std::collections::{HashMap, HashSet};

use crate::asset::material::NO_TEXTURE;
use crate::scene::{MeshId, PoolSizes, LOD_NOTHING};
use crate::world::{AssetLoader, PlacedGround};
use crate::Engine;

/// How full the pools may grow before what nothing draws is freed: shares of each pool, and
/// texture bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    pub vertices: f32,
    pub indices: f32,
    pub meshes: f32,
    pub materials: f32,
    pub textures: f32,
    pub texture_bytes: u64,
}

impl Default for Budget {
    /// A quarter of each pool, and 768 MiB of pictures: room for several squares' worth, so a
    /// place left a little way back is still loaded on return.
    fn default() -> Self {
        Self::share(0.25, 768 << 20)
    }
}

impl Budget {
    /// The default for [`PoolSizes::for_device`]'s pools: as many vertices and indices held
    /// before freeing as the default pools' quarter, and 512 MiB of pictures on an integrated GPU.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn for_device(kind: wgpu::DeviceType) -> Self {
        let (full, sizes) = (PoolSizes::default(), PoolSizes::for_device(kind));
        let mut b = Self::default();
        let keep = |share: f32, of: u64, now: u64| (share * of as f32 / now as f32).min(1.0);
        b.vertices = keep(b.vertices, full.vertices, sizes.vertices);
        b.indices = keep(b.indices, full.indices, sizes.indices);
        if kind == wgpu::DeviceType::IntegratedGpu {
            b.texture_bytes = 512 << 20;
        }
        b
    }

    /// `share` of every pool and `texture_bytes` of pictures.
    #[must_use]
    pub fn share(share: f32, texture_bytes: u64) -> Self {
        Self {
            vertices: share,
            indices: share,
            meshes: share,
            materials: share,
            textures: share,
            texture_bytes,
        }
    }
}

/// How full the pools are.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PoolUse {
    pub vertices: u64,
    pub vertex_capacity: u64,
    /// The largest free run of vertices and of indices: how fragmented the pools are.
    pub largest_vertex_run: u64,
    pub indices: u64,
    pub index_capacity: u64,
    pub largest_index_run: u64,
    pub meshes: usize,
    pub materials: usize,
    pub textures: usize,
    pub texture_bytes: u64,
    pub instances: u32,
}

impl PoolUse {
    #[must_use]
    pub fn of(engine: &Engine) -> Self {
        let s = &engine.scene;
        Self {
            vertices: s.vertices.used(),
            vertex_capacity: s.vertices.capacity(),
            largest_vertex_run: s.vertices.largest_free(),
            indices: s.indices.used(),
            index_capacity: s.indices.capacity(),
            largest_index_run: s.indices.largest_free(),
            meshes: s.live_meshes().count(),
            materials: engine.materials.live_materials(),
            textures: engine.materials.live_textures(),
            texture_bytes: engine.materials.texture_bytes(),
            instances: s.instance_count(),
        }
    }

    /// Whether any pool is past `budget`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn over(&self, engine: &Engine, budget: &Budget) -> bool {
        let share = |used: u64, cap: u64| used as f32 / cap.max(1) as f32;
        share(self.vertices, self.vertex_capacity) > budget.vertices
            || share(self.indices, self.index_capacity) > budget.indices
            || share(self.meshes as u64, engine.scene.sizes.meshes) > budget.meshes
            || share(
                self.materials as u64,
                u64::from(crate::materials::MAX_MATERIALS),
            ) > budget.materials
            || share(
                self.textures as u64,
                u64::from(crate::materials::MAX_TEXTURES),
            ) > budget.textures
            || self.texture_bytes > budget.texture_bytes
    }
}

/// The share of the budget an [`evict_oldest`] pass frees down to, so the next pass is a while
/// off.
pub const EVICT_TO: f32 = 0.85;

impl Budget {
    /// Every share and the bytes scaled by `k`.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn scaled(&self, k: f32) -> Self {
        Self {
            vertices: self.vertices * k,
            indices: self.indices * k,
            meshes: self.meshes * k,
            materials: self.materials * k,
            textures: self.textures * k,
            texture_bytes: (self.texture_bytes as f64 * f64::from(k)) as u64,
        }
    }
}

/// What a pass freed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Evicted {
    pub meshes: usize,
    pub materials: usize,
    pub textures: usize,
    pub ms: f64,
}

/// What a pass keeps whatever happens: the meshes drawn (with their degrade chains and shared
/// ranges), and the materials and textures held for themselves.
struct Roots {
    meshes: HashSet<u32>,
    materials: HashSet<u32>,
    textures: HashSet<u32>,
}

/// The drawn meshes and the materials and textures kept for themselves: pinned, the particles',
/// the placed ground's.
fn roots(engine: &Engine, ground: &[&PlacedGround]) -> Roots {
    let mut stack: Vec<u32> = engine
        .scene
        .instances()
        .map(|(_, i)| i.mesh.0)
        .chain(ground.iter().map(|g| g.mesh.0))
        .chain(engine.scene.pinned().map(|m| m.0))
        .chain(
            engine
                .particles
                .sprites
                .values()
                .flatten()
                .map(|s| s.mesh.0),
        )
        .collect();
    let mut meshes: HashSet<u32> = HashSet::new();
    while let Some(m) = stack.pop() {
        if !meshes.insert(m) {
            continue;
        }
        let Some(mesh) = engine.scene.mesh(MeshId(m)) else {
            continue;
        };
        if mesh.lod_next < LOD_NOTHING {
            stack.push(mesh.lod_next);
        }
        if let Some(s) = mesh.shares {
            stack.push(s.0);
        }
    }
    let (pinned_textures, pinned_materials) = engine.materials.pinned();
    let mut materials: HashSet<u32> = pinned_materials.into_iter().collect();
    for s in engine.particles.sprites.values().flatten() {
        materials.extend(s.draws.iter().map(|d| d.material));
    }
    let mut textures: HashSet<u32> = pinned_textures.into_iter().collect();
    textures.extend(
        ground
            .iter()
            .flat_map(|g| g.textures())
            .filter(|&t| t != NO_TEXTURE),
    );
    Roots {
        meshes,
        materials,
        textures,
    }
}

/// The textures `material` draws with, its face's maps among them.
fn material_textures(engine: &Engine, material: u32) -> Vec<u32> {
    engine
        .materials
        .material(material)
        .map_or_else(Vec::new, |r| {
            r.textures
                .iter()
                .copied()
                .filter(|&t| t != NO_TEXTURE)
                .chain(r.face_slots().into_iter().flatten())
                .collect()
        })
}

/// The textures that ride with `texture` (its companions).
fn companions(engine: &Engine, texture: u32) -> Vec<u32> {
    engine
        .materials
        .companions(texture)
        .map_or_else(Vec::new, |c| {
            c[..3]
                .iter()
                .copied()
                .filter(|&k| k != NO_TEXTURE)
                .collect()
        })
}

/// Frees every mesh, material and texture nothing draws (see the module header); `ground` is the
/// placed ground, whose meshes and pictures are kept whether or not its square is drawn yet.
pub fn evict<'g>(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    ground: impl IntoIterator<Item = &'g PlacedGround>,
) -> Evicted {
    let started = std::time::Instant::now();
    let ground: Vec<&PlacedGround> = ground.into_iter().collect();
    let Roots {
        meshes,
        mut materials,
        mut textures,
    } = roots(engine, &ground);
    // Materials.
    for &m in &meshes {
        if let Some(mesh) = engine.scene.mesh(MeshId(m)) {
            materials.extend(mesh.draws.iter().map(|d| d.material));
        }
    }
    // Textures, and their companions.
    for &m in &materials {
        if let Some(r) = engine.materials.material(m) {
            textures.extend(r.textures.iter().copied().filter(|&t| t != NO_TEXTURE));
            // A face's maps ride in its views word.
            textures.extend(r.face_slots().into_iter().flatten());
        }
    }
    let mut stack: Vec<u32> = textures.iter().copied().collect();
    while let Some(t) = stack.pop() {
        if let Some(c) = engine.materials.companions(t) {
            for &k in &c[..3] {
                if k != NO_TEXTURE && textures.insert(k) {
                    stack.push(k);
                }
            }
        }
    }
    // Free the rest.
    let gone_meshes: HashSet<u32> = engine
        .scene
        .live_meshes()
        .map(|m| m.0)
        .filter(|m| !meshes.contains(m))
        .collect();
    let gone_materials: HashSet<u32> = (0..u32::try_from(engine.materials.material_count())
        .unwrap_or(0))
        .filter(|&m| engine.materials.material_live(m) && !materials.contains(&m))
        .collect();
    let gone_textures: HashSet<u32> = (0..u32::try_from(engine.materials.texture_count())
        .unwrap_or(0))
        .filter(|&t| engine.materials.texture_live(t) && !textures.contains(&t))
        .collect();
    free(
        engine,
        loader,
        (gone_meshes, gone_materials, gone_textures),
        started,
    )
}

/// Frees what nothing draws as [`evict`] does, but what has been unused longest first
/// ([`crate::scene::Scene::unused_since`]), until the pools are under `target`; everything
/// unused when that is not enough. A mesh is never freed before what degrades to it or draws
/// its ranges, and a material or texture goes with the last mesh drawing it. A place left is
/// freed only once older ones are, so a return soon after reloads nothing.
pub fn evict_oldest<'g>(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    ground: impl IntoIterator<Item = &'g PlacedGround>,
    target: &Budget,
) -> Evicted {
    let started = std::time::Instant::now();
    let ground: Vec<&PlacedGround> = ground.into_iter().collect();
    let roots = roots(engine, &ground);
    let scene = &engine.scene;
    let live: Vec<u32> = scene.live_meshes().map(|m| m.0).collect();
    // Each unused mesh's age: the newest of its own and of every unused mesh that degrades to it
    // or draws its ranges, so freeing the oldest never leaves a link to a freed mesh.
    let mut unused: Vec<u32> = live
        .iter()
        .copied()
        .filter(|m| !roots.meshes.contains(m))
        .collect();
    unused.sort_by_key(|&m| std::cmp::Reverse(scene.unused_since(MeshId(m))));
    let mut age: HashMap<u32, u64> = HashMap::new();
    for &m in &unused {
        let at = scene.unused_since(MeshId(m));
        let mut stack = vec![m];
        while let Some(k) = stack.pop() {
            if roots.meshes.contains(&k) || age.get(&k).is_some_and(|&a| a >= at) {
                continue;
            }
            age.insert(k, at);
            if let Some(mesh) = scene.mesh(MeshId(k)) {
                if mesh.lod_next < LOD_NOTHING {
                    stack.push(mesh.lod_next);
                }
                if let Some(s) = mesh.shares {
                    stack.push(s.0);
                }
            }
        }
    }
    unused.sort_by_key(|m| age.get(m).copied().unwrap_or(0));
    // How many live meshes draw each material, and live materials and textures each texture.
    let mut material_refs: HashMap<u32, u32> = HashMap::new();
    for &m in &live {
        if let Some(mesh) = scene.mesh(MeshId(m)) {
            for d in &mesh.draws {
                *material_refs.entry(d.material).or_default() += 1;
            }
        }
    }
    let live_materials: Vec<u32> = (0..u32::try_from(engine.materials.material_count())
        .unwrap_or(0))
        .filter(|&m| engine.materials.material_live(m))
        .collect();
    let live_textures: Vec<u32> = (0..u32::try_from(engine.materials.texture_count()).unwrap_or(0))
        .filter(|&t| engine.materials.texture_live(t))
        .collect();
    let mut texture_refs: HashMap<u32, u32> = HashMap::new();
    for &m in &live_materials {
        for t in material_textures(engine, m) {
            *texture_refs.entry(t).or_default() += 1;
        }
    }
    for &t in &live_textures {
        for k in companions(engine, t) {
            *texture_refs.entry(k).or_default() += 1;
        }
    }
    let mut now = PoolUse::of(engine);
    let mut gone = (HashSet::new(), HashSet::new(), HashSet::new());
    // A texture nothing holds goes, and lets go of its companions.
    let drop_texture =
        |t: u32, refs: &mut HashMap<u32, u32>, gone: &mut HashSet<u32>, now: &mut PoolUse| {
            let mut stack = vec![t];
            while let Some(t) = stack.pop() {
                if roots.textures.contains(&t)
                    || refs.get(&t).copied().unwrap_or(0) > 0
                    || !engine.materials.texture_live(t)
                    || !gone.insert(t)
                {
                    continue;
                }
                now.textures = now.textures.saturating_sub(1);
                now.texture_bytes = now
                    .texture_bytes
                    .saturating_sub(engine.materials.slot_bytes(t));
                for k in companions(engine, t) {
                    if let Some(r) = refs.get_mut(&k) {
                        *r = r.saturating_sub(1);
                    }
                    stack.push(k);
                }
            }
        };
    // A material no mesh draws goes, and lets go of its textures.
    let drop_material = |m: u32,
                         texture_refs: &mut HashMap<u32, u32>,
                         gone: &mut (HashSet<u32>, HashSet<u32>, HashSet<u32>),
                         now: &mut PoolUse| {
        if roots.materials.contains(&m) || !gone.1.insert(m) {
            return;
        }
        now.materials = now.materials.saturating_sub(1);
        for t in material_textures(engine, m) {
            if let Some(r) = texture_refs.get_mut(&t) {
                *r = r.saturating_sub(1);
            }
            drop_texture(t, texture_refs, &mut gone.2, now);
        }
    };
    // What nothing holds at all goes first.
    for &m in &live_materials {
        if material_refs.get(&m).copied().unwrap_or(0) == 0 {
            drop_material(m, &mut texture_refs, &mut gone, &mut now);
        }
    }
    for &t in &live_textures {
        drop_texture(t, &mut texture_refs, &mut gone.2, &mut now);
    }
    // Then the oldest unused meshes, an age at a time, until under the target.
    let mut at = 0;
    while at < unused.len() && now.over(engine, target) {
        let a = age.get(&unused[at]).copied().unwrap_or(0);
        while at < unused.len() && age.get(&unused[at]).copied().unwrap_or(0) == a {
            let m = unused[at];
            at += 1;
            let Some(mesh) = engine.scene.mesh(MeshId(m)) else {
                continue;
            };
            gone.0.insert(m);
            now.meshes = now.meshes.saturating_sub(1);
            if mesh.shares.is_none() {
                now.vertices = now.vertices.saturating_sub(mesh.vertex_count);
                now.indices = now.indices.saturating_sub(mesh.index_count);
            }
            for d in &mesh.draws {
                let r = material_refs.entry(d.material).or_default();
                *r = r.saturating_sub(1);
                if *r == 0 {
                    drop_material(d.material, &mut texture_refs, &mut gone, &mut now);
                }
            }
        }
    }
    free(engine, loader, gone, started)
}

/// Frees `gone`'s meshes, materials and textures, and the loader's memos of them.
fn free(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    (gone_meshes, gone_materials, gone_textures): (HashSet<u32>, HashSet<u32>, HashSet<u32>),
    started: std::time::Instant,
) -> Evicted {
    for &m in &gone_meshes {
        engine.scene.free_mesh(MeshId(m));
        engine.renderer.rays.forget(MeshId(m));
    }
    for &m in &gone_materials {
        engine.materials.free_material(m);
    }
    for &t in &gone_textures {
        engine.materials.free_texture(t);
    }
    loader.forget(&gone_meshes, &gone_materials, &gone_textures);
    Evicted {
        meshes: gone_meshes.len(),
        materials: gone_materials.len(),
        textures: gone_textures.len(),
        ms: started.elapsed().as_secs_f64() * 1e3,
    }
}
