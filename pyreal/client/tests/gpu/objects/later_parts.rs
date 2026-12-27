//! Beside End of Retail's files, an older server's creatures, corpses and dressed things keep their
//! own look, though their setups are in `later_models::MODELS`; the Bael'Zharon statues and plain
//! props are drawn from End of Retail's. Fixture: the retail dats, the February 2005 and October
//! 1999 dats and a graphics device.

use std::path::PathBuf;

use pyreal_assets::material::PaletteSet;
use pyreal_assets::{ClothingTable, Decode};
use pyreal_client::app::App;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_dat::RetailDatStore;
use pyreal_primitives::{AssetSource, DataId, EraId, LocalTime, ObjectId, Quat, Vec3};
use pyreal_protocol::objects::{ItemCreateObject, ObjectCreatePayload};
use pyreal_protocol::types::physicsdesc::flags;
use pyreal_protocol::types::{AnimPartChange, ObjDesc, Subpalette, TextureMapChange};
use pyreal_protocol::Message;
use pyreal_rules::weenie::{bitfield, item_type};

use crate::common::gpu_lock;

/// A server object: its setup, item type and description bits, and what it is dressed in
/// (clothing table, palette template and base palette).
struct Thing {
    name: &'static str,
    setup: u32,
    obj_type: u32,
    bits: u32,
    dress: Option<(u32, u32, u32)>,
}

/// `thing`'s description as the server builds it from its clothing table.
fn look(store: &RetailDatStore, thing: &Thing) -> ObjDesc {
    let Some((clothing, template, palette)) = thing.dress else {
        return ObjDesc::default();
    };
    let id = DataId(clothing);
    let bytes = store.read(id).expect("the clothing table");
    let mut table = ClothingTable::decode_payload_in(store.era_of(id), id, &bytes).expect("reads");
    table.clothing_bases.entry(DataId(thing.setup)).or_default();
    let mut palettes = |id: DataId| {
        let bytes = store.read(id).expect("a palette set");
        PaletteSet::decode_payload_in(store.era_of(id), id, &bytes)
            .expect("reads")
            .palette_ids
    };
    let mut od = pyreal_animation::parts::ObjDesc {
        palette_id: DataId(palette),
        ..Default::default()
    };
    let setup = DataId(thing.setup);
    assert!(
        pyreal_chargen::dress::build_obj_desc(&table, setup, template, 0.5, &mut palettes, &mut od),
        "{}: the dress builds",
        thing.name
    );
    let byte = |n: u32| u8::try_from(n % 256).expect("a byte");
    ObjDesc {
        palette_id: od.palette_id.0,
        subpalettes: od
            .subpalettes
            .iter()
            .map(|s| Subpalette {
                sub_id: s.palette_set.0,
                offset: byte(s.offset),
                num_colors: byte(s.length),
            })
            .collect(),
        texture_changes: od
            .texture_changes
            .iter()
            .map(|c| TextureMapChange {
                part_index: byte(c.part_index),
                old_tex_id: c.old_texture.0,
                new_tex_id: c.new_texture.0,
            })
            .collect(),
        anim_part_changes: od
            .part_changes
            .iter()
            .map(|c| AnimPartChange {
                part_index: byte(c.part_index),
                part_id: c.part_id.0,
            })
            .collect(),
    }
}

/// How many parts of each of `things` the world of `era`, its files `store` in `dir`, draws from
/// End of Retail's files once the server makes it.
fn later_parts(
    era: EraId,
    store: &RetailDatStore,
    dir: Option<PathBuf>,
    things: &[Thing],
) -> Vec<(&'static str, usize)> {
    let _gpu = gpu_lock();
    let mut app = App::new(Config {
        headless: true,
        width: 320,
        height: 240,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        classic_dat_dir: dir,
        era: Some(era),
        ..Default::default()
    })
    .expect("a headless App over both sets of files");
    app.load_static_scene(SceneConfig {
        character: true,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain and a body");
    for _ in 0..4 {
        assert!(app.frame());
    }
    let mut out = Vec::new();
    for (k, thing) in (0u32..).zip(things) {
        let drawn = |app: &App| app.renderer().loader.stats.later_model_parts;
        let before = drawn(&app);
        let (block, camera) = {
            let w = app.world_state().expect("a world");
            (
                w.viewer_block().expect("the viewer block"),
                w.camera.frame(),
            )
        };
        let id = ObjectId(0x7000_0042 + k);
        let mut p = ObjectCreatePayload {
            id,
            objdesc: look(store, thing),
            ..Default::default()
        };
        p.physicsdesc.bitfield |= flags::SETUP | flags::POSITION;
        p.physicsdesc.setup_id = Some(thing.setup);
        p.physicsdesc.position = Some(pyreal_protocol::types::PositionWire {
            objcell_id: (u32::try_from(block.0).expect("a block") << 24)
                | (u32::try_from(block.1).expect("a block") << 16)
                | 1,
            frame: pyreal_protocol::types::Frame {
                origin: pyreal_physics::math::localtoglobal(&camera, Vec3::new(0.0, 4.0, -1.0))
                    .into(),
                orientation: Quat::IDENTITY.into(),
            },
        });
        p.physicsdesc.timestamps.instance = 1;
        p.wdesc.obj_type = thing.obj_type;
        p.wdesc.bitfield = thing.bits;
        app.probe_mut().objects_mut().apply_event(
            &SessionEvent::WorldObject {
                opcode: ItemCreateObject::OPCODE,
                body: pyreal_protocol::write_body(&ItemCreateObject(p)).expect("a create"),
            },
            LocalTime(1.0),
        );
        for _ in 0..8 {
            assert!(app.frame());
        }
        let bridge = app.renderer().bridge.as_ref().expect("the drawn world");
        assert!(bridge.showing(id).is_some(), "{} is drawn", thing.name);
        out.push((thing.name, drawn(&app) - before));
    }
    out
}

const fn creature(name: &'static str, setup: u32, dress: Option<(u32, u32, u32)>) -> Thing {
    Thing {
        name,
        setup,
        obj_type: item_type::CREATURE,
        bits: 0,
        dress,
    }
}

const fn prop(name: &'static str, setup: u32, bits: u32, dress: Option<(u32, u32, u32)>) -> Thing {
    Thing {
        name,
        setup,
        obj_type: item_type::MISC,
        bits,
        dress,
    }
}

const ALTAR: Thing = prop("Altar of Bael'Zharon", 0x0200_0359, 0, None);
const CHEST: Thing = prop("Chest", 0x0200_007C, 0, None);
const MATTEKAR: Thing = creature("Mattekar", 0x0200_0486, None);

#[test]
fn a_2005_servers_creatures_keep_their_own_look_beside_end_of_retails_files() {
    let priest = Some((0x1000_0497, 17, 0x0400_01C2));
    let golden = Some((0x1000_02C0, 0, 0x0400_10D5));
    let drawn = later_parts(
        EraId::Infiltration,
        &pyreal_dat::testing::open_classic_store_or_fail(),
        pyreal_dat::testing::classic_dat_dir(),
        &[
            creature("Tumerok High Priest", 0x0200_0040, priest),
            MATTEKAR,
            prop("a Mattekar's corpse", 0x0200_0486, bitfield::CORPSE, None),
            prop("Golden Chest", 0x0200_0A23, 0, golden),
            CHEST,
            ALTAR,
        ],
    );
    assert_eq!(
        drawn,
        [
            ("Tumerok High Priest", 0),
            ("Mattekar", 0),
            ("a Mattekar's corpse", 0),
            ("Golden Chest", 0),
            ("Chest", 2),
            ("Altar of Bael'Zharon", 28),
        ]
    );
}

#[test]
fn a_1999_servers_creatures_keep_their_own_look_beside_end_of_retails_files() {
    let drawn = later_parts(
        EraId::Launch,
        &pyreal_dat::testing::open_launch_store_or_fail(),
        pyreal_dat::testing::launch_dat_dir(),
        &[MATTEKAR, ALTAR],
    );
    assert_eq!(drawn, [("Mattekar", 0), ("Altar of Bael'Zharon", 28)]);
}
