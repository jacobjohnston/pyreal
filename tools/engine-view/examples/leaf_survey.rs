//! Lists the blended (alpha) surfaces the generated scenery draws, with each picture's size and
//! the share of its texels that show, and that show whole.
//!
//! Usage: `leaf_survey DAT_DIR`.

use std::collections::{BTreeMap, BTreeSet};

use pyreal_assets::{Decode, GfxObj, Scene, Setup, Surface};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_engine::asset::texture::TextureSource;
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&a[1]);
    let store = if pyreal_dat::holds_modern_dats(dir) {
        RetailDatStore::open_dir(dir)
    } else {
        RetailDatStore::open_classic_dir(dir)
    }
    .expect("dats");
    let mut found: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::Scene) {
        let Some(scene) = read::<Scene>(&store, DbType::Scene, id) else {
            continue;
        };
        for o in &scene.objects {
            let parts = if divine_type(o.obj_id) == Some(DbType::Setup) {
                read::<Setup>(&store, DbType::Setup, o.obj_id).map_or(Vec::new(), |s| s.parts)
            } else {
                vec![o.obj_id]
            };
            for p in parts {
                let Some(g) = read::<GfxObj>(&store, DbType::GfxObj, p) else {
                    continue;
                };
                for s in &g.surfaces {
                    found.entry(s.0).or_default().insert(o.obj_id.0);
                }
            }
        }
    }
    let src = TextureSource::new(&store);
    for (id, users) in found {
        let Some(s) = read::<Surface>(&store, DbType::Surface, DataId(id)) else {
            continue;
        };
        if s.surface_type & 0x1_0310 == 0 {
            continue;
        }
        let shares = s
            .orig_texture_id
            .and_then(|t| src.alpha(t, false).ok())
            .map(|(w, h, a)| {
                let of = |cut: u8| a.iter().filter(|&&v| v >= cut).count() * 100 / a.len().max(1);
                (w, h, of(5), of(128), of(250))
            });
        println!(
            "{id:#010X} type {:#X} picture {:?} (w, h, seen, half, whole) {shares:?} on {users:X?}",
            s.surface_type, s.orig_texture_id
        );
    }
}
