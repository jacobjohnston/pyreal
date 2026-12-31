//! Which edges of a mesh are outside corners to round, and how its triangles name them.

use glam::{Affine3A, Vec3};
use pyreal_engine::asset::corners::{
    edges, lay, round, uncovered, Beside, Edge, COUNT_SHIFT, MARK, MOST,
};
use pyreal_engine::asset::mesh::{MeshData, Sides, SubMesh, Vertex};
use pyreal_engine::rounding::rounded_shell;
use pyreal_primitives::DataId;

const X: Vec3 = Vec3::X;
const Y: Vec3 = Vec3::Y;
const UP: Vec3 = Vec3::new(0.0, 0.0, 3.0);

/// A wall three metres high along the floor from `a` to `b`, facing right of that way.
fn wall(a: Vec3, b: Vec3) -> [Vec3; 4] {
    [a, b, b + UP, a + UP]
}

fn mesh(walls: &[(&[Vec3; 4], Sides)]) -> MeshData {
    let mut m = MeshData::default();
    for (k, (quad, sides)) in walls.iter().enumerate() {
        let first = u32::try_from(m.vertices.len()).unwrap();
        let normal = (quad[1] - quad[0]).cross(quad[3] - quad[0]).normalize();
        m.vertices.extend(quad.iter().map(|p| Vertex {
            position: p.to_array(),
            normal: normal.to_array(),
            uv: [0.0; 2],
            extra: [0; 2],
        }));
        m.submeshes.push(SubMesh {
            surface_index: u16::try_from(k).unwrap(),
            surface: None,
            sides: *sides,
            first_index: u32::try_from(m.indices.len()).unwrap(),
            index_count: 6,
        });
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i: u32| first + i));
    }
    m
}

/// Two walls round an outside corner at the origin, 2 m and 1 m wide.
fn pillar() -> [[Vec3; 4]; 2] {
    [wall(X * -2.0, Vec3::ZERO), wall(Vec3::ZERO, Y)]
}

fn found(m: &MeshData) -> Vec<Edge> {
    edges(m, &|_| true, &[])
}

#[test]
fn an_outside_corner_is_found_once_for_each_face() {
    let [a, b] = pillar();
    let e = found(&mesh(&[(&a, Sides::One), (&b, Sides::One)]));
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].n.abs_diff_eq(e[1].other, 1e-5));
    for e in &e {
        assert!((e.a.distance(e.b) - 3.0).abs() < 1e-4);
        assert!((e.b - e.a).dot(e.n.cross(e.other)) > 0.0, "its way");
        assert!((e.most - 0.45).abs() < 1e-4, "of the narrower face");
    }
}

#[test]
fn an_inside_corner_a_split_wall_and_a_card_stay_square() {
    let inside = [wall(X * -2.0, Vec3::ZERO), wall(Vec3::ZERO, -Y)];
    let split = [wall(X * -2.0, Vec3::ZERO), wall(Vec3::ZERO, X)];
    for [a, b] in [inside, split] {
        assert_eq!(found(&mesh(&[(&a, Sides::One), (&b, Sides::One)])), []);
    }
    let [a, b] = pillar();
    assert_eq!(found(&mesh(&[(&a, Sides::One), (&b, Sides::Both)])), []);
    let m = mesh(&[(&a, Sides::One), (&b, Sides::One)]);
    assert_eq!(edges(&m, &|k| k == 0, &[]), [], "wood round the corner");
}

/// A wall whose end meets the middle of a taller stretch rounds only where the two meet.
#[test]
fn a_corner_is_cut_where_another_wall_runs_on() {
    let [a, b] = pillar();
    let step = [Vec3::ZERO, X, X + Vec3::Z, Vec3::Z];
    let e = found(&mesh(&[
        (&a, Sides::One),
        (&b, Sides::One),
        (&step, Sides::One),
    ]));
    let tall: Vec<_> = e.iter().filter(|e| e.other.dot(X) > 0.9).collect();
    assert_eq!(tall.len(), 1, "{e:?}");
    assert!((tall[0].a.distance(tall[0].b) - 2.0).abs() < 1e-4);
}

/// A corner that runs down through a floor is one edge to a storey.
#[test]
fn a_floor_parts_a_corner() {
    let [a, b] = pillar();
    let floor = [Vec3::Z, Vec3::Z - Y, Vec3::Z + X - Y, Vec3::Z + X];
    let e = found(&mesh(&[
        (&a, Sides::One),
        (&b, Sides::One),
        (&floor, Sides::One),
    ]));
    let mut long: Vec<_> = e
        .iter()
        .filter(|e| e.other.dot(X) > 0.9)
        .map(|e| e.a.distance(e.b))
        .collect();
    long.sort_by(f32::total_cmp);
    assert_eq!(long.len(), 2, "{e:?}");
    assert!((long[0] - 1.0).abs() < 1e-4 && (long[1] - 2.0).abs() < 1e-4);
}

/// The far face may be the next room's, and the next room may carry the wall straight on.
#[test]
fn the_room_next_door_counts() {
    let [a, b] = pillar();
    let own = mesh(&[(&a, Sides::One)]);
    let next = |quad: &[Vec3; 4]| {
        let moved = quad.map(|p| p - X * 10.0);
        mesh(&[(&moved, Sides::One)])
    };
    let at = Affine3A::from_translation(X * 10.0);
    let beside = |m: &MeshData| {
        edges(
            &own,
            &|_| true,
            &[Beside {
                mesh: m,
                rounds: &[true],
                at,
            }],
        )
    };
    assert_eq!(found(&own), []);
    assert_eq!(
        beside(&next(&b))
            .iter()
            .filter(|e| e.n.dot(Y) < -0.9)
            .count(),
        1
    );
    assert_eq!(beside(&next(&wall(Vec3::ZERO, X))), []);
}

#[test]
fn rounding_moves_nothing_and_names_the_edges() {
    let [a, b] = pillar();
    let was = mesh(&[(&a, Sides::One), (&b, Sides::One)]);
    let mut m = was.clone();
    let e = found(&was);
    let _ = round(&mut m, &|_| true, &e);
    assert_eq!(m.indices.len(), was.indices.len());
    let mut marked = 0;
    for (&i, &j) in m.indices.iter().zip(&was.indices) {
        let (v, w) = (m.vertices[i as usize], was.vertices[j as usize]);
        assert_eq!((v.position, v.normal, v.uv), (w.position, w.normal, w.uv));
        if v.extra[1] & MARK != 0 {
            marked += 1;
            let count = (v.extra[0] >> COUNT_SHIFT) as usize & MOST;
            let first = (i + (v.extra[0] >> 7)) as usize;
            assert_eq!(count, 1);
            let named = m.vertices[first];
            assert!(e
                .iter()
                .any(|e| e.a.to_array() == named.position && e.other.to_array() == named.normal));
        }
    }
    assert_eq!(marked, 12);
    let mut plain = was.clone();
    let _ = round(&mut plain, &|_| true, &[]);
    assert_eq!(plain, was);
}

/// A wall of two panels, one over the other, gives its corner both their pictures.
#[test]
fn a_corner_knows_each_picture_of_the_wall_past_it() {
    let [a, _] = pillar();
    let half = Vec3::Z * 1.5;
    let low = [Vec3::ZERO, Y, Y + half, half];
    let high = low.map(|p| p + half);
    let mut m = mesh(&[(&a, Sides::One), (&low, Sides::One), (&high, Sides::One)]);
    for (k, s) in m.submeshes.iter_mut().enumerate() {
        s.surface = Some(DataId(u32::try_from(k).unwrap()));
    }
    for v in &mut m.vertices {
        v.uv = [v.position[1] * 2.0, v.position[2]];
    }
    let e = found(&m);
    let own = e
        .iter()
        .find(|e| e.n.dot(Y) < -0.9)
        .expect("the wide wall's");
    let mut lie: Vec<_> = own
        .pieces
        .iter()
        .map(|p| (p.picture.surface, (p.to - p.from - 1.5).abs() < 1e-3))
        .collect();
    lie.sort_by_key(|p| p.0.map(|s| s.0));
    assert_eq!(lie, [(Some(DataId(1)), true), (Some(DataId(2)), true)]);
    let u = own.pieces[0].picture.u;
    assert!(u.truncate().abs_diff_eq(Y * 2.0, 1e-4), "{u}");

    let pictures = round(&mut m, &|_| true, &e);
    lay(&mut m, &pictures, |s| (s.0 != 2).then_some(s.0 + 10));
    for (at, s) in pictures {
        let want = if s.0 == 2 { 0 } else { s.0 + 11 };
        assert_eq!(m.vertices[at].extra[1] & 0x1FFFF, want);
    }
}

/// A building's wide walls round and its posts do not.
#[test]
fn a_building_s_posts_keep_their_edges() {
    let rounds = |wide: f32| {
        let [a, b] = [wall(X * -2.0, Vec3::ZERO), wall(Vec3::ZERO, Y * wide)];
        rounded_shell(&mesh(&[(&a, Sides::One), (&b, Sides::One)]), &[true; 2]).len()
    };
    assert_eq!(rounds(1.0), 2);
    assert_eq!(rounds(0.3), 0);
}

/// Two lengths of a wall that meet, one a little out of line, have no corner between them.
#[test]
fn a_wall_s_end_against_the_next_is_no_corner() {
    let [a, b] = pillar();
    let e = rounded_shell(&mesh(&[(&a, Sides::One), (&b, Sides::One)]), &[true; 2]);
    let next = mesh(&[(&wall(Y, Vec3::ZERO), Sides::One)]);
    let left = |gap: f32| {
        let beside = Beside {
            mesh: &next,
            rounds: &[true],
            at: Affine3A::from_translation(X * gap),
        };
        uncovered(e.clone(), &[beside], 0.05).len()
    };
    assert_eq!((left(0.011), left(0.5)), (0, 2));
}
