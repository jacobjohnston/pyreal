//! Lists every emitter in the dats that Pyreal draws as an acid cloud ([`pyreal_engine::puffs::ACID`]):
//! its picture, whether that picture is retail's flame puff recoloured, and the setups whose
//! default scripts make it, with how often each is placed.
//!
//! Usage: `acid_survey DAT_DIR`, or `acid_survey DAT_DIR --before` to count flame and light pictures too.

use std::collections::BTreeMap;

use pyreal_assets::hook::HookData;
use pyreal_assets::world::{EnvCell, LandblockInfo, ParticleEmitterInfo};
use pyreal_assets::{Decode, GfxObj, PhysicsScript, Setup, Surface};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_primitives::DataId;

fn read<T: Decode>(store: &RetailDatStore, kind: DbType, id: DataId) -> Option<T> {
    let bytes = store.read_typed(kind, id).ok()?;
    T::decode_payload_in(store.era_of(id), id, &bytes).ok()
}

fn additive(store: &RetailDatStore, gid: DataId) -> bool {
    read::<GfxObj>(store, DbType::GfxObj, gid).is_some_and(|g| {
        g.surfaces.iter().any(|s| {
            read::<Surface>(store, DbType::Surface, *s)
                .is_some_and(|s| s.surface_type & 0x1_0000 != 0)
        })
    })
}

fn picture(e: &ParticleEmitterInfo) -> DataId {
    if e.hw_gfxobj_id.0 != 0 {
        e.hw_gfxobj_id
    } else {
        e.gfxobj_id
    }
}

fn main() {
    use pyreal_animation::data::AnimAssets;
    let a: Vec<String> = std::env::args().collect();
    let store =
        std::sync::Arc::new(RetailDatStore::open_dir(std::path::Path::new(&a[1])).expect("dats"));
    let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store));
    let mut placed: BTreeMap<u32, u32> = BTreeMap::new();
    for id in store.ids_of(DbType::Cell) {
        if id.0 & 0xFFFF < 0x100 {
            continue;
        }
        if let Some(cell) = read::<EnvCell>(&store, DbType::Cell, id) {
            for o in &cell.static_objects {
                *placed.entry(o.id.0).or_default() += 1;
            }
        }
    }
    for id in store.ids_of(DbType::Lbi) {
        if let Some(info) = read::<LandblockInfo>(&store, DbType::Lbi, id) {
            for o in &info.objects {
                *placed.entry(o.id.0).or_default() += 1;
            }
        }
    }
    // Each acid emitter's setups (by their default scripts).
    let mut users: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in store.ids_of(DbType::Setup) {
        if divine_type(id) != Some(DbType::Setup) {
            continue;
        }
        let Some(s) = read::<Setup>(&store, DbType::Setup, id) else {
            continue;
        };
        let Some(script) =
            read::<PhysicsScript>(&store, DbType::PhysicsScript, s.default_script_id)
        else {
            continue;
        };
        for step in &script.script_data {
            if let HookData::CreateParticle(cp) = &step.hook.data {
                users.entry(cp.emitter_info_id.0).or_default().push(id.0);
            }
        }
    }
    for id in store.ids_of(DbType::ParticleEmitter) {
        let (Some(e), Some(info)) = (
            read::<ParticleEmitterInfo>(&store, DbType::ParticleEmitter, id),
            assets.emitter_info(id),
        ) else {
            continue;
        };
        let gid = picture(&e);
        let tone = pyreal_engine::lamps::tone(&store, gid);
        let fire = pyreal_engine::body_fire::fire_picture(&store, gid);
        let acid = pyreal_engine::puffs::is_acid(
            tone.green,
            additive(&store, gid),
            !a.iter().any(|f| f == "--before") && fire.is_some(),
            !a.iter().any(|f| f == "--before")
                && pyreal_engine::glow::glow_of(&store, gid).is_some(),
            info.total_particles <= 0 && info.total_seconds <= 0.0,
            info.is_parent_local != 0,
            (info.start_scale, info.final_scale),
            info.lifespan,
            info.max_particles,
        );
        if !acid {
            continue;
        }
        let setups: Vec<String> = users
            .get(&id.0)
            .map(|v| {
                v.iter()
                    .map(|s| format!("{s:#010X}x{}", placed.get(s).copied().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        println!(
            "{:#010X} pic {:#010X} flame {} ptype {:?} max {} life {:.1} scale {:.1}->{:.1} setups [{}]",
            id.0,
            gid.0,
            fire.is_some(),
            info.particle_type,
            info.max_particles,
            info.lifespan,
            info.start_scale,
            info.final_scale,
            setups.join(" ")
        );
    }
}
