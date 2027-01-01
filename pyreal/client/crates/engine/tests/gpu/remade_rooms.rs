//! A pack's remade rooms placed among the Town Network's own rooms.

use std::sync::Arc;

use glam::Vec3;
use pyreal_art_pack::{ArtPack, PackLod, PackMaterial, PackModel, PackPrimitive, VERTEX_FLOATS};
use pyreal_assets::art_pack::{DrawsOn, ManifestCell, CELL_MODEL_IDS};
use pyreal_engine::cells;
use pyreal_engine::world::{place_rooms, AssetLoader, Planner};
use pyreal_engine::Camera;
use pyreal_primitives::DataId;

/// A box from `lo` to `hi` as one primitive.
fn block(lo: Vec3, hi: Vec3) -> PackPrimitive {
    let mut vertices = Vec::new();
    for k in 0..8 {
        let mut v = [0.0; VERTEX_FLOATS];
        v[0] = if k & 1 == 0 { lo.x } else { hi.x };
        v[1] = if k & 2 == 0 { lo.y } else { hi.y };
        v[2] = if k & 4 == 0 { lo.z } else { hi.z };
        v[5] = 1.0;
        vertices.extend_from_slice(&v);
    }
    let faces = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let indices: Vec<u32> = faces
        .iter()
        .flat_map(|f| [f[0], f[1], f[2], f[0], f[2], f[3]])
        .collect();
    PackPrimitive {
        vertices: vertices.into(),
        indices: indices.into(),
        material: PackMaterial {
            base_color: [1.0; 4],
            base_color_image: None,
            normal_image: None,
            normal_scale: 1.0,
            metal_rough_image: None,
            metallic: 0.0,
            roughness: 1.0,
            occlusion_image: None,
            occlusion_strength: 1.0,
            alpha_cutoff: None,
            double_sided: true,
            emissive: 0.0,
            emissive_image: None,
            brew: None,
            blink: None,
            scroll: None,
            pool: false,
            retail: None,
            height_image: None,
            coverage: false,
            mirror: None,
            vista: None,
        },
        piece: None,
    }
}

/// The pack's ceiling cell 0x000701A8 over the room 0x00070145: a vault over its 10 m square and
/// a chandelier hung from it at the room's lamp, as vault.py makes it (cell metres, 6 m up).
fn vault_pack() -> ArtPack {
    let model = DataId(CELL_MODEL_IDS);
    ArtPack {
        models: vec![PackModel {
            id: model,
            foliage: false,
            wind: 0.0,
            trunk: true,
            far: true,
            lods: vec![PackLod {
                distance: f32::INFINITY,
                primitives: vec![
                    block(Vec3::new(-5.0, -5.0, 0.0), Vec3::new(5.0, 5.0, 1.0)),
                    block(Vec3::new(-0.4, -4.3, -3.4), Vec3::new(0.8, -3.4, -1.5)),
                ],
                views: None,
                shadows_only: false,
            }],
            bounds: ([0.0, 0.0, 0.0], 7.5),
            fingerprint: None,
            draws_on: DrawsOn::Any,
            alike: false,
            least_scale: 0.0,
            dated: None,
            bare: false,
            blocks: Vec::new(),
            lights: Vec::new(),
            fountain: None,
            waking: None,
            credit: pyreal_assets::art_pack::Credit::default(),
        }],
        cells: vec![ManifestCell {
            cell: DataId(0x0007_01A8),
            environment: DataId(0x0D00_00CA),
            shape: 0,
            hide: vec![DataId(0x0500_2EAC)],
            model,
            statics: Vec::new(),
        }],
        ..Default::default()
    }
}

/// The developer's reports in 0x00070145, 0.9 m apart walking south: the chandelier the pack
/// hangs in the ceiling cell above is seen from both, though the ceiling's portal has left the
/// view of the second (the client's 53.6 degree view at 3840x2160).
#[test]
fn a_remade_rooms_chandelier_is_seen_from_the_room_it_hangs_in() {
    let (store, region) = super::stream::setup();
    let mut engine = super::engine();
    let mut loader =
        AssetLoader::with_pack(pyreal_engine::pack::EnginePack::new(Arc::new(vault_pack())));
    let plan = Planner::new(&region).block(&store, &region, (0, 7));
    let slots = place_rooms(&mut engine, &mut loader, &store, &plan, Vec3::ZERO);
    let ceiling = engine.cells.slot_of(0x0007_01A8).expect("the ceiling cell");
    assert!(slots.contains(&ceiling));
    assert_eq!(loader.stats.remade_cells, 1);
    // The model is placed at the ceiling cell's frame after the cell's own polygons.
    let at = Vec3::new(70.0, -80.0, 6.0);
    let model_slot = engine
        .scene
        .instances()
        .filter(|(_, i)| Vec3::from(i.transform.translation).distance(at) < 0.01)
        .max_by_key(|(id, _)| *id)
        .map(|(_, i)| i.cell & 0x00FF_FFFF)
        .expect("the model");

    let seen = |position: Vec3, slot: u32| {
        let camera = Camera {
            position,
            yaw: -3.044_448,
            pitch: 0.06,
            fov_y: 53.642_387_f32.to_radians(),
            cell: Some(0x0007_0145),
            ..Camera::default()
        };
        let v = engine.cells.visibility(
            &camera.view_projection(3840.0 / 2160.0),
            camera.position,
            camera.cell,
            500.0,
            1.0,
        );
        !cells::is_empty(&v.rects[slot as usize])
    };
    let first = Vec3::new(70.8428, -76.862_13, 1.145_216_6);
    let second = Vec3::new(70.934_22, -77.7876, 1.145_216_7);
    assert!(
        seen(first, ceiling) && !seen(second, ceiling),
        "the ceiling's portal leaves the view between the reports"
    );
    // Between, before and after the reports along the walk, and a step to either side.
    let step = (second - first).normalize();
    for k in -4..=8 {
        #[allow(clippy::cast_precision_loss)]
        let p = first + step * (k as f32 * 0.25);
        for side in [-0.5, 0.0, 0.5] {
            let q = p + Vec3::new(-step.y, step.x, 0.0) * side;
            assert!(seen(q, model_slot), "the chandelier unseen from {q}");
        }
    }
}
