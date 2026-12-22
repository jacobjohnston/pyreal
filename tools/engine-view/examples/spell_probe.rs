//! Prints spells by id: name, school, caster and target effects, and every hook and emitter of
//! the scripts a script table plays for those effects.
//!
//! Usage: `spell_probe DAT_DIR SCRIPT_TABLE SPELL...`

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::hooks::HookKind;
use pyreal_assets::{Decode, SpellTable};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

fn emitter(a: &dyn AnimAssets, id: DataId, at: &str) {
    let Some(e) = a.emitter_info(id) else {
        println!("{at}    emitter {:#010X} will not read", id.0);
        return;
    };
    let spr = pyreal_engine::particles::sprite_of(&e).0;
    println!(
        "{at}    emitter {:#010X} etype {} ptype {:?} sprite {spr:#010X} gfx {:#010X} hw {:#010X}",
        id.0, e.emitter_type, e.particle_type, e.gfxobj_id.0, e.hw_gfxobj_id.0
    );
    println!(
        "{at}      rate {:.3} max {} init {} total {}/{:.2}s life {:.2}+-{:.2} local {}",
        e.birthrate,
        e.max_particles,
        e.initial_particles,
        e.total_particles,
        e.total_seconds,
        e.lifespan,
        e.lifespan_rand,
        e.is_parent_local
    );
    println!(
        "{at}      offset {:?} {:.2}..{:.2} a {:?} {:.2}..{:.2} b {:?} {:.2}..{:.2} c {:?} {:.2}..{:.2}",
        e.offset_dir,
        e.min_offset,
        e.max_offset,
        e.a,
        e.min_a,
        e.max_a,
        e.b,
        e.min_b,
        e.max_b,
        e.c,
        e.min_c,
        e.max_c
    );
    println!(
        "{at}      scale {:.2}->{:.2} +-{:.2} trans {:.2}->{:.2} +-{:.2}",
        e.start_scale, e.final_scale, e.scale_rand, e.start_trans, e.final_trans, e.trans_rand
    );
}

fn script(a: &dyn AnimAssets, id: DataId, at: &str, depth: u32) {
    let Some(s) = a.script(id) else {
        println!("{at}  script {:#010X} will not read", id.0);
        return;
    };
    for step in &s.steps {
        let at = format!("{at} {:#010X}@{:.2}", id.0, step.start_time);
        match &step.hook.kind {
            HookKind::CreateParticle(c) | HookKind::CreateBlockingParticle(c) => {
                let o = c.offset.origin;
                println!(
                    "{at}  create{} slot {} part {} at [{:.2} {:.2} {:.2}] rot {:?}",
                    if matches!(step.hook.kind, HookKind::CreateBlockingParticle(_)) {
                        "(blocking)"
                    } else {
                        ""
                    },
                    c.emitter_id,
                    c.part_index,
                    o.x,
                    o.y,
                    o.z,
                    c.offset.rotation
                );
                emitter(a, c.emitter_info_id, &at);
            }
            HookKind::CallPes(p) if depth < 4 => {
                println!("{at}  call {:#010X} after {:.2}", p.pes.0, p.pause);
                script(a, p.pes, &format!("{at}>"), depth + 1);
            }
            other => println!("{at}  {other:?}"),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(&args[1]);
    let store = Arc::new(
        if pyreal_dat::holds_modern_dats(dir) {
            RetailDatStore::open_dir(dir)
        } else {
            RetailDatStore::open_classic_dir(dir)
        }
        .expect("dats"),
    );
    let a = pyreal_world_data::anim_assets::DatAnimAssets::new(Arc::clone(&store));
    let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).expect("hex");
    if args[2] == "tables" {
        // Every script of each script table named after it, in full.
        for t in &args[3..] {
            let Some(table) = a.script_table(DataId(hex(t))) else {
                println!("== table {t}: will not read");
                continue;
            };
            println!("== table {t}");
            for (kind, list) in &table.scripts {
                for m in list {
                    println!(
                        "  {kind:#X} mod {:.2} -> {:#010X}",
                        m.modifier, m.script_id.0
                    );
                    script(&a, m.script_id, &format!("  {kind:#X}"), 0);
                }
            }
        }
        return;
    }
    if args[2] == "scripts" {
        for s in &args[3..] {
            println!("== script {s}");
            script(&a, DataId(hex(s)), " ", 0);
        }
        return;
    }
    let table = a.script_table(DataId(hex(&args[2])));
    let st = DataId(0x0E00_000E);
    let spells =
        SpellTable::decode_payload_in(store.era_of(st), st, &store.read_portal(st).expect("reads"))
            .expect("spell table");
    for s in &args[3..] {
        let id: u32 = s.parse().expect("spell id");
        let Some(sp) = spells.spells.get(&id) else {
            println!("== {id}: not in this era");
            continue;
        };
        println!(
            "== {id} {} | school {} category {} caster {:#X} target {:#X} fizzle {:#X} target type {:#X} comps {:?}",
            sp.name,
            sp.school,
            sp.category,
            sp.caster_effect,
            sp.target_effect,
            sp.fizzle_effect,
            sp.non_component_target_type,
            sp.comps
        );
        println!("   {}", sp.description);
        let Some(t) = &table else { continue };
        for (role, kind) in [("caster", sp.caster_effect), ("target", sp.target_effect)] {
            if kind == 0 {
                continue;
            }
            for m in t.scripts.get(&kind).into_iter().flatten() {
                println!(
                    "  {role} {kind:#X} mod {:.2} -> {:#010X}",
                    m.modifier, m.script_id.0
                );
                script(&a, m.script_id, &format!("  {role}"), 0);
            }
        }
    }
}
