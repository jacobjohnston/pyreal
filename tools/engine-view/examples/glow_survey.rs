//! Lists every particle emitter's picture Pyreal draws as light ([`pyreal_engine::glow::glow_of`]):
//! its shape, colour, strength and spread, how far its light's middle lies from the picture's, and
//! the emitters that draw it.
//!
//! Usage: `glow_survey DAT_DIR` (End of Retail's files, or an older portal.dat and cell.dat)

use std::collections::BTreeMap;

use pyreal_assets::world::ParticleEmitterInfo;
use pyreal_assets::{Decode, GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::texture::TextureSource;
use pyreal_engine::glow;
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

/// Where the light of picture `gfx` lies, over its half width, from its middle.
fn middle(store: &RetailDatStore, gfx: DataId) -> Option<glam::Vec2> {
    let g: GfxObj = read(store, DbType::GfxObj, gfx)?;
    let s: Surface = read(store, DbType::Surface, *g.surfaces.first()?)?;
    let (w, h, px) = TextureSource::new(store).bgra(s.orig_texture_id?).ok()?;
    Some(glow::middle(w, h, &px))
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
    let mut users: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::ParticleEmitter) {
        if let Some(e) = read::<ParticleEmitterInfo>(&store, DbType::ParticleEmitter, id) {
            let pic = if e.hw_gfxobj_id.0 != 0 {
                e.hw_gfxobj_id
            } else {
                e.gfxobj_id
            };
            users.entry(pic.0).or_default().push(id.0);
        }
    }
    for (pic, emitters) in users {
        let id = DataId(pic);
        let m = middle(&store, id).unwrap_or_default();
        if let Some(g) = glow::glow_of(&store, id) {
            println!(
                "{pic:#010X} {:?} colour [{:.2} {:.2} {:.2}] strength {:.2} spread {:.2} middle [{:.2} {:.2}] emitters {emitters:X?}",
                g.kind, g.colour.x, g.colour.y, g.colour.z, g.strength, g.spread, m.x, m.y
            );
        }
    }
}
