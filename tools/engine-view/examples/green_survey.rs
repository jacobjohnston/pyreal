//! Lists every emitter in the dats whose picture is green, with the role Pyreal gives it
//! ([`pyreal_engine::roles::role_of`]), whether its picture is light (a ball or a star) and who
//! makes it: setups by their default scripts, physics script tables and motion tables.
//!
//! Usage: `green_survey DAT_DIR` (tab-separated, one emitter a line).

use std::collections::{BTreeMap, BTreeSet};

use pyreal_assets::hook::HookData;
use pyreal_assets::motion::{MotionTable, PhysicsScriptTable};
use pyreal_assets::world::ParticleEmitterInfo;
use pyreal_assets::{Animation, Decode, GfxObj, PhysicsScript, Setup, Surface};
use pyreal_dat::{divine_type, DbType, RetailDatStore};
use pyreal_engine::scene::{Draw, MeshId, PipelineKind};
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

/// Picture `gid` as the engine reads it, its mesh aside.
fn sprite(store: &RetailDatStore, gid: DataId) -> pyreal_engine::particles::Sprite {
    let (size, colour, slender) = pyreal_engine::puffs::picture(store, gid);
    let pipeline = if additive(store, gid) {
        PipelineKind::Additive
    } else {
        PipelineKind::Translucent
    };
    pyreal_engine::particles::Sprite {
        mesh: MeshId(0),
        draws: vec![Draw {
            first_index: 0,
            index_count: 0,
            material: 0,
            pipeline,
            marks: pyreal_engine::object_shaders::Effects::NONE,
        }],
        cards: Vec::new(),
        mode: pyreal_engine::asset::object::near_mode(store, gid),
        reach: pyreal_engine::particles::DRAW_DISTANCE,
        tone: pyreal_engine::lamps::tone(store, gid),
        size,
        colour,
        slender,
        half: pyreal_engine::puffs::picture_half(store, gid),
        bound: pyreal_engine::particles::picture_bound(store, gid),
        fire: pyreal_engine::body_fire::fire_picture(store, gid),
        glow: pyreal_engine::glow::glow_of(store, gid),
        soft: pyreal_engine::particles::soft_edge(store, gid),
        beam: pyreal_engine::beams::beam_of(store, gid),
        spark: None,
    }
}

/// The emitters a script makes, with those of the scripts it calls.
fn emitters(
    scripts: &BTreeMap<u32, (Vec<u32>, Vec<u32>)>,
    id: u32,
    seen: &mut BTreeSet<u32>,
    out: &mut BTreeSet<u32>,
) {
    if !seen.insert(id) {
        return;
    }
    if let Some((made, called)) = scripts.get(&id) {
        out.extend(made);
        for c in called {
            emitters(scripts, *c, seen, out);
        }
    }
}

fn hooks(data: &HookData, made: &mut Vec<u32>, called: &mut Vec<u32>) {
    match data {
        HookData::CreateParticle(cp) => {
            made.push(cp.emitter_info_id.0);
        }
        HookData::CallPes(c) => called.push(c.pes.0),
        _ => {}
    }
}

#[allow(clippy::too_many_lines)] // one walk over the dats
fn main() {
    use pyreal_animation::data::AnimAssets;
    let a: Vec<String> = std::env::args().collect();
    let store =
        std::sync::Arc::new(RetailDatStore::open_dir(std::path::Path::new(&a[1])).expect("dats"));
    let assets = pyreal_world_data::anim_assets::DatAnimAssets::new(std::sync::Arc::clone(&store));
    let ids = |kind: DbType| {
        store
            .ids_of(kind)
            .into_iter()
            .filter(move |id| divine_type(*id) == Some(kind))
    };
    // Each script's emitters and the scripts it calls.
    let mut scripts: BTreeMap<u32, (Vec<u32>, Vec<u32>)> = BTreeMap::new();
    for id in ids(DbType::PhysicsScript) {
        if let Some(s) = read::<PhysicsScript>(&store, DbType::PhysicsScript, id) {
            let (mut made, mut called) = (Vec::new(), Vec::new());
            for step in &s.script_data {
                hooks(&step.hook.data, &mut made, &mut called);
            }
            scripts.insert(id.0, (made, called));
        }
    }
    let mut users: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
    let mut tell = |script: u32, who: String| {
        let mut out = BTreeSet::new();
        emitters(&scripts, script, &mut BTreeSet::new(), &mut out);
        for e in out {
            users.entry(e).or_default().insert(who.clone());
        }
    };
    for id in ids(DbType::Setup) {
        if let Some(s) = read::<Setup>(&store, DbType::Setup, id) {
            tell(s.default_script_id.0, format!("setup:{:#010X}", id.0));
        }
    }
    for id in ids(DbType::PhysicsScriptTable) {
        if let Some(t) = read::<PhysicsScriptTable>(&store, DbType::PhysicsScriptTable, id) {
            for list in t.script_table.values() {
                for s in list {
                    tell(s.script_id.0, format!("phs:{:#010X}", id.0));
                }
            }
        }
    }
    // Each animation's emitters, told by the motion tables that play it.
    let mut anims: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for id in ids(DbType::Anim) {
        if let Some(an) = read::<Animation>(&store, DbType::Anim, id) {
            let (mut made, mut called) = (Vec::new(), Vec::new());
            for f in &an.part_frames {
                for h in &f.hooks {
                    hooks(&h.data, &mut made, &mut called);
                }
            }
            let mut out: BTreeSet<u32> = made.into_iter().collect();
            for c in called {
                emitters(&scripts, c, &mut BTreeSet::new(), &mut out);
            }
            if !out.is_empty() {
                anims.insert(id.0, out);
            }
        }
    }
    for id in ids(DbType::MTable) {
        if let Some(t) = read::<MotionTable>(&store, DbType::MTable, id) {
            let all = t
                .cycles
                .iter()
                .chain(&t.modifiers)
                .chain(t.links.values().flatten());
            for m in all {
                for ad in &m.anims {
                    for e in anims.get(&ad.anim_id.0).into_iter().flatten() {
                        users
                            .entry(*e)
                            .or_default()
                            .insert(format!("mtable:{:#010X}", id.0));
                    }
                }
            }
        }
    }
    println!(
        "emitter\tpicture\tadditive\tlight\trole\tptype\tmax\tlife\tscale\tlocal\tendless\tusers"
    );
    for id in ids(DbType::ParticleEmitter) {
        let (Some(e), Some(info)) = (
            read::<ParticleEmitterInfo>(&store, DbType::ParticleEmitter, id),
            assets.emitter_info(id),
        ) else {
            continue;
        };
        let gid = if e.hw_gfxobj_id.0 != 0 {
            e.hw_gfxobj_id
        } else {
            e.gfxobj_id
        };
        let s = sprite(&store, gid);
        if !s.tone.green {
            continue;
        }
        let role = pyreal_engine::roles::role_of(gid.0, &s, &info);
        let who: Vec<String> = users.get(&id.0).into_iter().flatten().cloned().collect();
        println!(
            "{:#010X}\t{:#010X}\t{}\t{}\t{role:?}\t{:?}\t{}\t{:.1}\t{:.2}->{:.2}\t{}\t{}\t{}",
            id.0,
            gid.0,
            s.additive(),
            s.glow.map_or("-".into(), |g| format!("{:?}", g.kind)),
            info.particle_type,
            info.max_particles,
            info.lifespan,
            info.start_scale,
            info.final_scale,
            info.is_parent_local != 0,
            info.total_particles <= 0 && info.total_seconds <= 0.0,
            who.join(" ")
        );
    }
}
