//! The parts of an object first seen while playing, read and shaped on worker threads: each
//! part's near mesh, those it gives way to, and what its surfaces are to the art pack, with the
//! lamps of its setup. The frame then only puts them into the pools
//! ([`crate::world::AssetLoader::parts_ready`]).

use std::collections::HashMap;

use pyreal_assets::fingerprint::Fingerprint;
use pyreal_assets::{Decode, GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;

use crate::asset::mesh::{gfxobj_mesh, MeshData};
use crate::asset::object::{degrade_chain, near_mesh};
use crate::jobs::{Jobs, Pending};
use crate::lamps::Examined;

/// What a worker made of some parts.
#[derive(Debug, Default)]
pub(crate) struct Made {
    /// Each part, its near mesh ([`near_mesh`]) and all the meshes it draws.
    pub parts: Vec<(u32, Option<DataId>, Vec<u32>)>,
    pub meshes: Vec<(u32, MeshData)>,
    /// Each surface's ground in the pack, and the fingerprints that took.
    pub grounds: Vec<(u32, Option<u8>)>,
    pub prints: Vec<(u32, Option<Fingerprint>)>,
    /// Its setup's.
    pub lamps: Option<(u32, Examined)>,
}

/// The parts being made or made already.
#[derive(Debug, Default)]
pub(crate) struct ModelsAhead {
    /// Threads of their own, so a crowd's pictures do not hold up its models.
    jobs: Option<Jobs>,
    /// Each part and setup asked for: the meshes it draws once made, `None` until then.
    // ORDER-OK: looked up by part.
    pub parts: HashMap<u32, Option<Vec<u32>>>,
    pub waiting: Vec<Pending<Made>>,
    /// Meshes made and not yet in the pools.
    // ORDER-OK: looked up by graphics object.
    pub meshes: HashMap<u32, MeshData>,
}

impl ModelsAhead {
    pub fn jobs(&mut self) -> &Jobs {
        self.jobs.get_or_insert_with(|| Jobs::named(2, "models"))
    }
}

fn decode<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// The pack's ground of the picture `surface` lays, by the picture's fingerprint `print`.
pub(crate) fn ground_of(
    pack: &pyreal_art_pack::ArtPack,
    store: &RetailDatStore,
    surface: DataId,
    print: impl FnOnce(DataId) -> Option<Fingerprint>,
) -> Option<u8> {
    let t = decode::<Surface>(store, DbType::Surface, surface)?.orig_texture_id?;
    pack.material_for(t, &[], false, || print(t))
        .and_then(|i| pack.materials.get(i))
        .and_then(|m| m.matter.ground)
}

/// Reads and shapes `parts`, and examines `setup`'s lamps.
pub(crate) fn make(
    store: &RetailDatStore,
    pack: Option<&pyreal_art_pack::ArtPack>,
    setup: Option<DataId>,
    parts: &[u32],
) -> Made {
    let mut made = Made {
        lamps: setup.map(|s| (s.0, Examined::new(store, s))),
        ..Made::default()
    };
    // ORDER-OK: membership alone.
    let (mut shaped, mut seen) = (
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    for &part in parts {
        let near = near_mesh(store, DataId(part));
        let further = near.map_or_else(Vec::new, |n| degrade_chain(store, n));
        let draws: Vec<DataId> = near
            .into_iter()
            .chain(further.into_iter().filter_map(|l| l.mesh))
            .collect();
        made.parts
            .push((part, near, draws.iter().map(|d| d.0).collect()));
        for id in draws {
            if !shaped.insert(id.0) {
                continue;
            }
            let Some(obj) = decode::<GfxObj>(store, DbType::GfxObj, id) else {
                continue;
            };
            let mesh = gfxobj_mesh(&obj);
            let surfaces = mesh.submeshes.iter().filter_map(|s| s.surface);
            for s in surfaces.filter(|_| pack.is_some()) {
                if let (Some(pack), true) = (pack, seen.insert(s.0)) {
                    let prints = &mut made.prints;
                    let ground = ground_of(pack, store, s, |t| {
                        let print = pyreal_art_pack::fingerprint::of_record(store, t);
                        prints.push((t.0, print));
                        print
                    });
                    made.grounds.push((s.0, ground));
                }
            }
            made.meshes.push((id.0, mesh));
        }
    }
    made
}
