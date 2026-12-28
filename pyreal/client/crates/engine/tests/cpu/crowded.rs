//! A crowded frame's particles: draws joined, the farthest dropped past the most, and the volumes
//! past a crowd's budget summed in place of marched.

use glam::{Affine3A, Quat, Vec3};
use pyreal_engine::asset::mesh::Vertex;
use pyreal_engine::object_shaders::Effects;
use pyreal_engine::particles::{
    joined, mark_cards, move_joined, Batch, Drawn, Look, Particles, CARD_CORNERS, CARD_INDICES,
    CARD_PIECES, CARD_SIZE, MAX_CARDS, MAX_PARTICLES, PARTICLE_SIZE,
};
use pyreal_engine::puffs::{DUST, SNOW, STEAM};
use pyreal_engine::scene::{Draw, PipelineKind};

fn batch(card: u32, pipeline: PipelineKind, first: u32, count: u32, distance: f32) -> Batch {
    Batch {
        draw: Draw {
            first_index: card * 6,
            index_count: 6,
            material: 0,
            pipeline,
            marks: Effects::default(),
        },
        card: None,
        first,
        count,
        distance,
    }
}

/// [`batch`] with its card in the particles' buffer.
fn carded(card: u32, pipeline: PipelineKind, first: u32, count: u32, distance: f32) -> Batch {
    Batch {
        card: Some(card),
        ..batch(card, pipeline, first, count, distance)
    }
}

/// Each batch's card, first and count.
fn cards(batches: &[Batch]) -> Vec<(u32, u32, u32)> {
    batches
        .iter()
        .map(|b| (b.draw.first_index / 6, b.first, b.count))
        .collect()
}

#[test]
fn light_of_one_card_is_one_draw_and_laid_pictures_keep_their_order() {
    let glow = PipelineKind::Additive;
    let (out, from) = joined(
        &[
            batch(1, glow, 0, 2, 9.0),
            batch(2, glow, 2, 1, 8.0),
            batch(1, glow, 3, 3, 7.0),
        ],
        &mut [],
    );
    assert_eq!(cards(&out), [(1, 0, 5), (2, 5, 1)]);
    assert_eq!(from, [(0, 2), (3, 3), (2, 1)]);
    let laid = PipelineKind::Translucent;
    let (out, from) = joined(
        &[
            batch(1, laid, 0, 2, 9.0),
            batch(1, laid, 2, 1, 8.0),
            batch(2, laid, 3, 1, 7.0),
            batch(1, laid, 4, 1, 6.0),
        ],
        &mut [],
    );
    assert_eq!(cards(&out), [(1, 0, 3), (2, 3, 1), (1, 4, 1)]);
    assert_eq!(from, [(0, 2), (2, 1), (3, 1), (4, 1)]);
}

#[test]
fn whatever_is_on_a_kept_card_is_one_draw_in_its_order() {
    let (glow, laid) = (PipelineKind::Additive, PipelineKind::Translucent);
    let run = [
        carded(1, laid, 0, 2, 9.0),
        carded(2, glow, 2, 1, 8.0),
        carded(3, laid, 3, 1, 7.0),
        carded(1, glow, 4, 1, 6.0),
    ];
    let (out, from) = joined(&run, &mut []);
    assert_eq!(cards(&out), [(1, 0, 5)]);
    assert_eq!(from, [(0, 2), (2, 1), (3, 1), (4, 1)]);
    // Not past something drawn between, nor with a picture drawn from the pools.
    assert_eq!(cards(&joined(&run, &mut [7.5]).0), [(1, 0, 3), (3, 3, 2)]);
    let pooled = [run[0], batch(1, laid, 2, 1, 8.0), run[2]];
    assert_eq!(joined(&pooled, &mut []).0.len(), 3);
}

#[test]
fn an_instance_is_told_its_card_and_its_blend_and_keeps_whether_it_is_in_a_cell() {
    let size = usize::try_from(PARTICLE_SIZE).expect("small");
    let mut bytes = vec![0; size * 4];
    // Its cell is its fifteenth word.
    let word = |k: usize| k * size + 56..k * size + 60;
    for k in [1, 3] {
        bytes[word(k)].copy_from_slice(&0xA9B4_0100u32.to_le_bytes());
    }
    let batches = [
        carded(5, PipelineKind::Additive, 0, 2, 9.0),
        carded(2, PipelineKind::Translucent, 2, 1, 8.0),
        batch(7, PipelineKind::Translucent, 3, 1, 7.0),
    ];
    mark_cards(&mut bytes, &batches);
    let words = [0, 1, 2, 3].map(|k| {
        let w = bytes[word(k)].try_into().expect("a word");
        u32::from_le_bytes(w)
    });
    assert_eq!(words, [5 << 2 | 2, 5 << 2 | 3, 2 << 2, 1]);
}

/// A corner at `x`, `y`, its texture coordinate the same.
fn corner((x, y): (f32, f32)) -> Vertex {
    Vertex {
        position: [x, y, 0.5],
        uv: [x, y],
        ..Vertex::default()
    }
}

/// The triangles kept card `k` draws, each corner its place and texture coordinate.
fn triangles(p: &Particles, k: u32) -> Vec<[f32; 5]> {
    let words: Vec<f32> = p
        .card_corners
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| f32::from_le_bytes(*w))
        .collect();
    let card = usize::try_from(CARD_SIZE).expect("small") / 4 * k as usize;
    let corner = |c: usize| {
        let three = &words[card + c / 3 * 16..][..16];
        let row = &three[c % 3 * 4..][..4];
        [row[0], row[1], row[2], row[3], three[12 + c % 3]]
    };
    CARD_INDICES.map(|c| corner(c.into())).to_vec()
}

#[test]
fn a_kept_card_draws_its_pictures_triangles() {
    let [a, b, c, d] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(corner);
    let flat = |v: &[Vertex]| -> Vec<[f32; 5]> {
        v.iter()
            .map(|v| {
                let [x, y, z] = v.position;
                [x, y, z, v.uv[0], v.uv[1]]
            })
            .collect()
    };
    let mut p = Particles::default();
    // A square however its triangles start is one card of its four corners.
    for (k, square) in [[a, b, c, a, c, d], [b, c, a, d, a, c]].iter().enumerate() {
        let k = u32::try_from(k).expect("two");
        assert_eq!(p.keep_corners(square), Some((k, 1)));
        assert_eq!(triangles(&p, k), flat(&[a, b, c, a, c, d]));
    }
    assert_eq!(CARD_CORNERS, 4);
    // Two that share no edge, or wind apart, are a card each, their second triangle a line.
    assert_eq!(p.keep_corners(&[a, b, c, a, d, c]), Some((2, 2)));
    assert_eq!(triangles(&p, 2), flat(&[a, b, c, a, c, c]));
    assert_eq!(triangles(&p, 3), flat(&[a, d, c, a, c, c]));
}

#[test]
fn a_long_picture_or_one_past_the_room_is_drawn_from_the_pools() {
    let [a, b, c, d] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(corner);
    let square = [a, b, c, a, c, d];
    let mut p = Particles::default();
    assert_eq!(p.keep_corners(&[]), None);
    assert_eq!(p.keep_corners(&square.repeat(CARD_PIECES + 1)), None);
    assert!(p.card_corners.is_empty());
    for _ in 0..MAX_CARDS {
        assert!(p.keep_corners(&square).is_some());
    }
    assert_eq!(p.keep_corners(&square), None);
}

#[test]
fn nothing_is_joined_past_what_is_drawn_between() {
    let glow = PipelineKind::Additive;
    let run = [batch(1, glow, 0, 1, 9.0), batch(1, glow, 1, 1, 7.0)];
    assert_eq!(joined(&run, &mut [3.0, 12.0]).0.len(), 1);
    assert_eq!(joined(&run, &mut [3.0, 8.0, 12.0]).0.len(), 2);
    assert_eq!(joined(&run, &mut [7.0]).0.len(), 2);
}

#[test]
fn the_instances_move_with_their_draws() {
    let size = usize::try_from(PARTICLE_SIZE).expect("small");
    let mut bytes: Vec<u8> = (0..5u8).flat_map(|k| vec![k; size]).collect();
    move_joined(&mut bytes, &[(0, 1), (2, 2), (1, 1)]);
    let order: Vec<u8> = bytes.chunks(size).map(|c| c[0]).collect();
    // What the draws do not cover stays.
    assert_eq!(order, [0, 2, 3, 1, 4]);
}

fn ball(kind: u8, group: u32, distance: f32) -> Drawn {
    Drawn {
        sprite: 0x0100_0FC3,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::IDENTITY,
            Vec3::new(0.0, distance, 0.0),
        ),
        alpha: 0.5,
        cell: 0,
        distance,
        light: false,
        look: Look::Puff(kind),
        age: 0.5,
        seed: 0,
        group,
    }
}

#[test]
fn particles_go_far_to_near_then_by_picture_then_as_they_came() {
    let one = |sprite, distance, seed| Drawn {
        sprite,
        seed,
        look: Look::Picture,
        ..ball(STEAM, 1, distance)
    };
    let mut p = Particles {
        external: vec![
            one(2, 3.0, 0),
            one(1, 3.0, 1),
            one(2, 3.0, 2),
            one(9, 0.0, 3),
            one(9, 700.5, 4),
            one(1, 3.000_001, 5),
        ],
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    let order: Vec<u32> = p.drawn.iter().map(|d| d.seed).collect();
    assert_eq!(order, [4, 5, 1, 0, 2, 3]);
}

#[test]
fn past_the_most_particles_the_farthest_go() {
    #[allow(clippy::cast_precision_loss)] // a distance
    let mut p = Particles {
        external: (0..MAX_PARTICLES + 100)
            .map(|k| ball(STEAM, 1, 1.0 + k as f32 * 0.01))
            .collect(),
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    assert_eq!(p.drawn.len(), MAX_PARTICLES);
    #[allow(clippy::cast_precision_loss)] // a distance
    let most = 1.0 + MAX_PARTICLES as f32 * 0.01;
    assert!(p.drawn.iter().all(|d| d.distance < most));
}

/// A frame of `bodies` of `kind`, 8 m off and 2 m apart, seen along them; each run's distance and
/// whether it is summed, and every ball drawn.
fn crowd(kind: u8, view: bool, bodies: u32) -> (Vec<(f32, bool)>, u32) {
    #[allow(clippy::cast_precision_loss)] // a few
    let mut p = Particles {
        external: (0..bodies)
            .flat_map(|g| (0..6).map(move |_| ball(kind, g, 8.0 + 2.0 * g as f32)))
            .collect(),
        crowd_view: view.then(|| {
            glam::Mat4::perspective_infinite_reverse_rh(1.0, 1.6, 0.1)
                * glam::Mat4::look_at_rh(Vec3::ZERO, Vec3::Y, Vec3::Z)
        }),
        ..Particles::default()
    };
    p.collect(Vec3::ZERO, &[], |_| true);
    let runs = p.puff_runs.clone();
    (
        runs.iter().map(|r| (r.2, p.run_eased(*r))).collect(),
        p.puffs.1,
    )
}

/// Snow is drawn by its light look whatever the crowd ([`pyreal_engine::lobes`]): the budget
/// sums none of it.
#[test]
fn snow_is_never_summed_whatever_the_crowd() {
    assert!(crowd(SNOW, true, 2).0.iter().all(|r| !r.1));
    assert!(crowd(SNOW, false, 30).0.iter().all(|r| !r.1));
    let (runs, balls) = crowd(SNOW, true, 30);
    assert_eq!((runs.len(), balls), (30, 180), "every body is still drawn");
    assert!(runs.iter().all(|r| !r.1), "{runs:?}");
}

/// Dust is summed whole wherever vapour is summed, one body or a crowd.
#[test]
fn dust_is_summed_whole_whatever_the_crowd() {
    assert!(crowd(DUST, true, 1).0.iter().all(|r| r.1));
    assert!(crowd(DUST, false, 30).0.iter().all(|r| !r.1));
    let (runs, balls) = crowd(DUST, true, 30);
    assert_eq!((runs.len(), balls), (30, 180), "every body is still drawn");
    assert!(runs.iter().all(|r| r.1), "{runs:?}");
}
