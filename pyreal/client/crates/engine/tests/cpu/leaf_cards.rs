//! Leaf cards drawn as one triangle each.

use std::sync::Arc;

use glam::{Vec2, Vec3};
use pyreal_art_pack::{Image, PackImages, PackLod, PackMaterial, PackPrimitive, VERTEX_FLOATS};
use pyreal_engine::asset::mesh::{MeshData, LEAF_CARD};
use pyreal_engine::leaf_cards::{triangle_round, trim, Triangles};
use pyreal_engine::pack::lod_mesh;

const SIDE: usize = 64;

/// Whether texel `i` lies in a leaf: a diamond in the middle of the picture.
fn leaf(i: usize) -> bool {
    (i % SIDE).abs_diff(SIDE / 2) + (i / SIDE).abs_diff(SIDE / 2) < SIDE / 3
}

fn images() -> PackImages {
    let texels = (0..SIDE * SIDE).flat_map(|i| [40, 90, 30, if leaf(i) { 255 } else { 0 }]);
    PackImages::from(vec![Image {
        width: 64,
        height: 64,
        srgb: true,
        levels: vec![Arc::new(texels.collect())],
        format: None,
    }])
}

/// Two cards side by side, the second showing the picture `repeats` times across.
fn cards(cutoff: Option<f32>, repeats: f32) -> PackLod {
    let mut vertices = Vec::new();
    for (x, times) in [(0.0, 1.0), (5.0, repeats)] {
        for [u, v] in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
            let mut f = [0.0f32; VERTEX_FLOATS];
            f[..3].copy_from_slice(&[x + 2.0 * u, 0.0, 3.0 * v]);
            f[4] = -1.0;
            f[10..12].copy_from_slice(&[u * times, v]);
            vertices.extend(f);
        }
    }
    let material = PackMaterial {
        base_color: [1.0; 4],
        base_color_image: Some(0),
        normal_image: None,
        normal_scale: 1.0,
        metal_rough_image: None,
        metallic: 0.0,
        roughness: 0.8,
        occlusion_image: None,
        occlusion_strength: 0.0,
        alpha_cutoff: cutoff,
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
    };
    PackLod {
        distance: f32::INFINITY,
        primitives: vec![PackPrimitive {
            vertices: vertices.into(),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7].into(),
            material,
            piece: None,
        }],
        views: None,
        shadows_only: false,
    }
}

fn trimmed(lod: &PackLod) -> (MeshData, MeshData) {
    let before = lod_mesh(lod);
    let mut after = before.clone();
    trim(&mut after, lod, &images(), &mut Triangles::new());
    (before, after)
}

/// The triangle holds every texel the picture keeps, and is smaller than two halves of the square.
#[test]
fn a_leafs_triangle_holds_all_of_it() {
    let keeps: Vec<bool> = (0..SIDE * SIDE).map(leaf).collect();
    let [a, b, c] = triangle_round(SIDE, &keeps).expect("a triangle");
    let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
    assert!(side(a, b, c) * 0.5 < 1.0);
    #[allow(clippy::cast_precision_loss)]
    for i in (0..keeps.len()).filter(|&i| keeps[i]) {
        let p = Vec2::new((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5) / SIDE as f32;
        assert!(side(a, b, p) > 0.0 && side(b, c, p) > 0.0 && side(c, a, p) > 0.0);
    }
}

/// Nothing kept has no triangle.
#[test]
fn an_empty_picture_has_no_triangle() {
    assert_eq!(triangle_round(SIDE, &[false; SIDE * SIDE]), None);
}

/// A card that shows its picture once becomes one marked triangle in the card's own plane, its
/// picture lying where it did; one that repeats it is left as it was.
#[test]
fn only_a_whole_card_becomes_one_triangle() {
    let (before, after) = trimmed(&cards(Some(0.5), 2.0));
    assert_eq!((before.indices.len(), after.indices.len()), (12, 9));
    assert_eq!(after.submeshes[0].index_count, 9);
    assert_eq!(after.vertices.len(), 7);
    assert_eq!((after.center, after.radius), (before.center, before.radius));
    let corners: Vec<_> = after
        .indices
        .iter()
        .map(|&i| after.vertices[i as usize])
        .collect();
    for v in &corners[..3] {
        assert_ne!(v.extra[0] & LEAF_CARD, 0);
        let at = Vec3::new(2.0 * v.uv[0], 0.0, 3.0 * v.uv[1]);
        assert!(Vec3::from(v.position).distance(at) < 1e-4);
    }
    assert!(corners[3..].iter().all(|v| v.extra[0] & LEAF_CARD == 0));
    let facing = |t: &[[f32; 3]]| {
        let [a, b, c] = [t[0], t[1], t[2]].map(Vec3::from);
        (b - a).cross(c - a).y.signum()
    };
    let old: Vec<_> = before.indices[..3]
        .iter()
        .map(|&i| before.vertices[i as usize].position)
        .collect();
    let new: Vec<_> = corners[..3].iter().map(|v| v.position).collect();
    assert!((facing(&old) - facing(&new)).abs() < 0.5);
}

/// A picture that is not cut out keeps its square.
#[test]
fn an_uncut_card_keeps_its_square() {
    let (before, after) = trimmed(&cards(None, 1.0));
    assert_eq!(before.indices.len(), after.indices.len());
    assert!(after.vertices.iter().all(|v| v.extra[0] == 0));
}
