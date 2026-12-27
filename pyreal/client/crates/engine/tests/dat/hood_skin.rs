//! The skin inside what a head wears is shaded alike, whichever picture draws it.

use std::collections::HashMap;

use pyreal_assets::GfxObj;
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::mesh::{gfxobj_mesh, shade_inside, MeshData, SHADE_REACH};
use pyreal_engine::face_detail::{far_head, kept_skin, shape_head};
use pyreal_primitives::DataId;

/// The people's own head.
const HEAD: DataId = DataId(0x0100_005A);
/// A hood's head model, its cloth, and the forehead and neck it brings.
const HOOD: DataId = DataId(0x0100_48E8);
const HOOD_CLOTH: DataId = DataId(0x0800_1778);
const HOOD_SKIN: DataId = DataId(0x0800_1757);

fn made(store: &RetailDatStore, id: DataId) -> MeshData {
    let obj: GfxObj = super::decode(store, DbType::GfxObj, id).expect("the head decodes");
    gfxobj_mesh(&obj)
}

/// Every place where two of `mesh`'s `keep` pictures meet, the shade of each.
fn seams(mesh: &MeshData, keep: &[DataId]) -> Vec<(u32, u32)> {
    let mut at: HashMap<[i32; 3], Vec<(usize, u32)>> = HashMap::new();
    for (k, s) in mesh.submeshes.iter().enumerate() {
        if !s.surface.is_some_and(|f| keep.contains(&f)) {
            continue;
        }
        for &i in &mesh.indices[s.first_index as usize..(s.first_index + s.index_count) as usize] {
            let v = &mesh.vertices[i as usize];
            #[allow(clippy::cast_possible_truncation)]
            let place = v.position.map(|x| (x * 5000.0).round() as i32);
            at.entry(place).or_default().push((k, v.extra[1] & 0xFF));
        }
    }
    at.values()
        .flat_map(|v| {
            v.iter()
                .flat_map(move |a| v.iter().filter(move |b| a.0 < b.0).map(move |b| (a.1, b.1)))
        })
        .collect()
}

#[test]
fn a_hoods_own_skin_is_skin_and_its_cloth_is_not() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let keep = kept_skin(&store, HOOD, HEAD);
    assert!(keep.contains(&HOOD_SKIN));
    assert!(!keep.contains(&HOOD_CLOTH));
    // A cap's hair stays what covers the skin: painted in the palette's hair entries.
    let cap = kept_skin(&store, DataId(0x0100_049E), HEAD);
    assert!(!cap.is_empty() && !cap.contains(&DataId(0x0800_0C26)));
    // A head is not worn over itself.
    assert!(kept_skin(&store, HEAD, HEAD).is_empty());
}

/// Near and far, the skin inside what a head wears is one shade where its pictures meet: in a hood
/// that brings skin of its own, and under a hat that shades some of the face's pictures alone.
#[test]
fn skin_under_headgear_meets_in_one_shade() {
    let store = pyreal_dat::testing::open_store_or_fail();
    // The hood, the Chef's Hat, the Siraluun Headdress and the Helm of Gratitude.
    for id in [
        HOOD,
        DataId(0x0100_216E),
        DataId(0x0100_26FD),
        DataId(0x0100_399D),
    ] {
        let keep = kept_skin(&store, id, HEAD);
        let mut mesh = made(&store, id);
        assert!(shade_inside(&mut mesh, &keep, SHADE_REACH), "{id}");
        for head in [shape_head(&store, id, &mesh), far_head(&store, id, &mesh)] {
            let seams = seams(&head, &keep);
            assert!(seams.iter().any(|(a, _)| *a > 10), "{id}: none is shaded");
            for (a, b) in seams {
                assert!(a.abs_diff(b) <= 2, "{id}: {a} beside {b}");
            }
        }
    }
}
