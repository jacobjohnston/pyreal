//! What a head wears over its face stays in front of the detailed face.

use glam::Vec3;
use pyreal_assets::{GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_engine::asset::mesh::{gfxobj_mesh, MeshData};
use pyreal_engine::face_detail::{far_head, is_bare_head, is_face_picture, shape_head};
use pyreal_primitives::DataId;

/// The furthest the shader moves a point out with its picture's height, metres.
const PUSH: f32 = 0.012;

/// How far along `d` from `o` the ray meets triangle `t`.
fn hit(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let s = (o - t[0]) / e1.dot(p);
    let q = s.cross(e1);
    let (u, v, h) = (s.dot(p), d.dot(q), e2.dot(q));
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && h > 0.0).then_some(h)
}

/// `mesh`'s triangles drawing face pictures, or the others, every point out as far as its words let
/// its picture's height push it.
fn triangles(store: &RetailDatStore, mesh: &MeshData, face: bool) -> Vec<[Vec3; 3]> {
    let drawn = |s: Option<DataId>| {
        s.and_then(|s| super::decode::<Surface>(store, DbType::Surface, s))
            .and_then(|s| s.orig_texture_id)
            .is_some_and(|t| is_face_picture(store, t))
    };
    let whole = |word: u32| f32::from(255 - u8::try_from(word & 255).expect("a byte")) / 255.0;
    mesh.submeshes
        .iter()
        .filter(|s| drawn(s.surface) == face)
        .flat_map(|s| {
            mesh.indices[s.first_index as usize..(s.first_index + s.index_count) as usize]
                .as_chunks::<3>()
                .0
        })
        .map(|t| {
            t.map(|i| {
                let v = &mesh.vertices[i as usize];
                let word = v.extra[0];
                let push = if word & 0x1_0000 == 0 {
                    0.0
                } else {
                    whole(word >> 8).min(whole(word >> 17))
                };
                Vec3::from(v.position) + Vec3::from(v.normal) * push * PUSH
            })
        })
        .collect()
}

/// The Eye Patch and the Circle of Raven Might lie over the face as retail makes them, near and far,
/// however far the face's pictures push it out.
#[test]
fn a_face_stays_behind_what_is_worn_over_it() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for id in [0x0100_305C, 0x0100_3C14].map(DataId) {
        let obj: GfxObj = super::decode(&store, DbType::GfxObj, id).expect("the head decodes");
        let made = gfxobj_mesh(&obj);
        let face = triangles(&store, &made, true);
        // Places on what is worn with the face within 3 cm behind and none before them.
        let mut over = Vec::new();
        for t in triangles(&store, &made, false) {
            let out = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            for (b, c) in [(0.33, 0.33), (0.1, 0.1), (0.8, 0.1), (0.1, 0.8)] {
                let p = t[0] + (t[1] - t[0]) * b + (t[2] - t[0]) * c;
                let near =
                    |d: Vec3, r: f32| face.iter().any(|f| hit(p, d, f).is_some_and(|h| h < r));
                if near(-out, 0.03) && !near(out, 0.06) {
                    over.push((p, out));
                }
            }
        }
        assert!(over.len() > 10, "{id}: {} places", over.len());
        for head in [shape_head(&store, id, &made), far_head(&store, id, &made)] {
            let face = triangles(&store, &head, true);
            for (p, out) in &over {
                let before = face
                    .iter()
                    .filter_map(|f| hit(*p, *out, f))
                    .fold(1.0, f32::min);
                assert!(before > 0.03, "{id}: the face is {before} m before {p}");
            }
        }
    }
}

/// A bare head's face is pushed out as far as its pictures say: nothing is worn over it.
#[test]
fn a_bare_face_is_held_back_by_nothing() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let id = DataId(0x0100_005A);
    assert!(is_bare_head(&store, id));
    let obj: GfxObj = super::decode(&store, DbType::GfxObj, id).expect("the head decodes");
    let head = shape_head(&store, id, &gfxobj_mesh(&obj));
    assert!(head.vertices.iter().any(|v| v.extra[0] & 0x1_0000 != 0));
    assert!(head.vertices.iter().all(|v| v.extra[0] >> 17 == 0));
}
