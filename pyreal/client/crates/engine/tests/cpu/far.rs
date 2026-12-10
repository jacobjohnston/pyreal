//! The far terrain's quadtree: levels coarsen with distance, the near square is left to the exact
//! cells but for the skirt round its edge, the field's bounds hold its heights, and a far
//! landmark's coarse levels keep the ground it stands on.

use glam::{Vec2, Vec3};
use pyreal_engine::camera::Camera;
use pyreal_engine::far::{levels_for, near_blocks, ranges, select, FarField, PATCH, TEXEL};
use pyreal_primitives::num::math::{cosf, sinf};

/// A 512-texel field of rolling ground with a 400 m near square in its middle.
fn field() -> FarField {
    let size = 512u32;
    let n = size as usize;
    let heights = (0..n * n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            sinf(x * 0.05) * 40.0 + cosf(y * 0.03) * 25.0
        })
        .collect();
    let half = size as f32 * TEXEL * 0.5;
    FarField {
        origin: Vec2::splat(-half),
        size,
        extent: size,
        heights,
        colours: vec![[90, 110, 60, 255]; n * n],
        water: Vec::new(),
        water_side: 0,
        wet: false,
        near_min: Vec2::splat(-200.0),
        near_max: Vec2::splat(200.0),
        smooth: false,
        prepared: None,
        footings: Vec::new(),
    }
}

/// Level `level`'s bilinear height at `at`, texels from the field's origin.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn level_height(f: &FarField, level: u32, at: Vec2) -> f32 {
    let (s, h) = f.height_level(level);
    let p = at / (1u32 << level) as f32;
    let (x, y) = (p.x as usize, p.y as usize);
    let t = p - p.floor();
    let v = |x: usize, y: usize| h[y.min(s as usize - 1) * s as usize + x.min(s as usize - 1)];
    (v(x, y) * (1.0 - t.x) + v(x + 1, y) * t.x) * (1.0 - t.y)
        + (v(x, y + 1) * (1.0 - t.x) + v(x + 1, y + 1) * t.x) * t.y
}

#[test]
fn bounds_hold_every_height_of_their_node() {
    let f = field();
    let levels = levels_for(f.size);
    assert_eq!(PATCH << (levels - 1), f.size);
    let b = f.bounds(levels);
    let n = f.size as usize;
    let (lo, hi) = f
        .heights
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    assert_eq!(b[levels as usize - 1], vec![(lo, hi)], "the root holds all");
    // A level-0 node's box holds its own corner heights.
    let span = PATCH as usize;
    let count = n / span;
    let (i, j) = (5, 7);
    let (l, h) = b[0][j * count + i];
    for (x, y) in [(i * span, j * span), ((i + 1) * span, (j + 1) * span)] {
        let v = f.heights[y * n + x];
        assert!(l <= v && v <= h);
    }
}

#[test]
fn levels_coarsen_with_distance_and_leave_the_near_square_alone() {
    let f = field();
    let levels = levels_for(f.size);
    let b = f.bounds(levels);
    let r = ranges(800.0, levels);
    let cam = Camera {
        position: Vec3::new(0.0, 0.0, 120.0),
        far: 1.0e5,
        ..Camera::default()
    };
    // Looking every way at once: no frustum.
    let nodes = select(&f, &b, &r, cam.position, &[]);
    assert!(!nodes.is_empty());
    for node in &nodes {
        let span = (PATCH << node.level) as f32 * TEXEL;
        let (min, max) = (node.origin, node.origin + Vec2::splat(span));
        let quad = Vec2::splat((1u32 << node.level) as f32 * TEXEL);
        assert!(
            !(min.cmpge(f.near_min + quad).all() && max.cmple(f.near_max - quad).all()),
            "{node:?} lies wholly in the near square past its skirt"
        );
        // A node is never coarser than its distance allows, nor finer than one level below.
        let d = (cam.position.truncate().clamp(min, max) - cam.position.truncate()).length();
        if node.level > 0 {
            assert!(d + 130.0 >= r[node.level as usize - 1], "{node:?} at {d}");
        }
        assert_eq!(node.morph.1, r[node.level as usize]);
    }
    let finest = nodes.iter().filter(|n| n.level == 0).count();
    let coarse = nodes.iter().filter(|n| n.level >= 2).count();
    assert!(finest > 0 && coarse > 0, "{finest} fine, {coarse} coarse");

    // Facing north, the nodes behind the eye are left out.
    let ahead = select(&f, &b, &r, cam.position, &cam.frustum(16.0 / 9.0));
    assert!(ahead.len() < nodes.len());
    assert!(ahead
        .iter()
        .all(|n| n.origin.y + (PATCH << n.level) as f32 * TEXEL > -1.0));
}

/// With the near square's edge on the nodes' own edges, the nodes just inside it are still drawn,
/// so their skirt hangs under the exact cells' edge all round.
#[test]
fn the_nodes_round_the_near_square_hang_its_skirt() {
    let mut f = field();
    // A level-0 node is 384 m; the field's origin is a multiple of it.
    f.near_min = Vec2::splat(-384.0);
    f.near_max = Vec2::splat(384.0);
    let levels = levels_for(f.size);
    let b = f.bounds(levels);
    let nodes = select(
        &f,
        &b,
        &ranges(800.0, levels),
        Vec3::new(0.0, 0.0, 120.0),
        &[],
    );
    let drawn = |p: Vec2| {
        nodes.iter().any(|n| {
            let span = (PATCH << n.level) as f32 * TEXEL;
            p.cmpge(n.origin).all() && p.cmple(n.origin + Vec2::splat(span)).all()
        })
    };
    for t in (0..32).map(|k| -372.0 + k as f32 * 24.0) {
        for p in [
            Vec2::new(t, -383.0),
            Vec2::new(t, 383.0),
            Vec2::new(-383.0, t),
            Vec2::new(383.0, t),
        ] {
            assert!(drawn(p), "no skirt at {p}");
        }
    }
}

/// The levels about a far tree are those its distance picks with the eye's slack, and the next
/// coarser one; the far trees reach farther with the far terrain, thinning past eight rings, and
/// the haze stretches with a reach past Extreme's.
#[test]
fn far_trees_follow_the_far_terrain_and_the_haze_its_reach() {
    use pyreal_engine::far::levels_near;
    use pyreal_engine::world::{far_tree_keep, far_tree_rings, FAR_TREE_BLOCKS, FAR_TREE_MOST};
    assert_eq!(levels_near(1000.0, 500.0, 0.0), 0..=1);
    assert_eq!(levels_near(1000.0, 2500.0, 0.0), 2..=3);
    assert_eq!(levels_near(1000.0, 1900.0, 200.0), 1..=3);
    assert_eq!(far_tree_rings(4, 25), FAR_TREE_BLOCKS);
    assert_eq!(far_tree_rings(4, 6), 2);
    assert_eq!(far_tree_rings(4, 52), 16);
    assert_eq!(far_tree_rings(4, 127), FAR_TREE_MOST);
    assert!((far_tree_keep(FAR_TREE_BLOCKS) - 1.0).abs() < 1e-6);
    assert!((far_tree_keep(16) - 0.25).abs() < 1e-6);
    use pyreal_engine::atmosphere::{fog_end_for, HAZE_REACH};
    assert!((fog_end_for(2400.0, 3000.0) - 2400.0).abs() < 1e-3);
    assert!((fog_end_for(2400.0, HAZE_REACH * 4.0) - 9600.0).abs() < 1e-2);
}

/// The exact cells' square keeps to the world's blocks: at its edge the far rings take the rest.
#[test]
fn the_near_square_keeps_to_the_world() {
    assert_eq!(near_blocks(0x80, 4), (0x7C, 0x85));
    assert_eq!(near_blocks(0xFC, 4), (0xF8, 0xFF));
    assert_eq!(near_blocks(0x02, 4), (0x00, 0x07));
}

/// A building on a summit three texels wide, as Asheron's Castle's: the coarse levels drawn
/// within its reach (and the one the last morphs to) hold its ground, the rest are left as
/// sampled, and the bounds hold the ground held up.
#[test]
fn a_far_landmark_keeps_the_summit_it_stands_on() {
    let mut f = field();
    let n = f.size as usize;
    f.heights = vec![0.0; n * n];
    for y in 101..=103 {
        for x in 101..=103 {
            f.heights[y * n + x] = 100.0;
        }
    }
    let at = Vec2::new(102.5, 102.5);
    assert!(
        level_height(&f, 3, at) < 50.0,
        "a coarse level cuts the summit off"
    );
    // Drawn out to past level 2's start (1000 m): levels 1, 2 and 3 hold it.
    let xy = f.origin + at * TEXEL;
    f.pin_landmarks([(xy, 2500.0)], 1000.0);
    assert_eq!(f.footings.len(), 1);
    for level in 1..=3 {
        assert!(level_height(&f, level, at) >= 99.9, "level {level}");
    }
    assert!(
        level_height(&f, 4, at) < 50.0,
        "level 4 is drawn past its reach"
    );
    let levels = levels_for(f.size);
    let b = f.bounds(levels);
    for (level, nodes) in b.iter().take(3).enumerate() {
        let span = (PATCH as usize) << level;
        let count = n.div_ceil(span);
        let (x, y) = (102 / span, 102 / span);
        assert!(nodes[y * count + x].1 >= 99.9, "level {level}'s bounds");
    }
}

/// A landmark by the water holds no water texel up, so the far shore stays where it is.
#[test]
fn a_far_landmark_leaves_the_water_alone() {
    let mut f = field();
    let n = f.size as usize;
    f.heights = vec![0.0; n * n];
    f.heights[102 * n + 102] = 10.0;
    for y in 0..n {
        for x in 104..n {
            f.colours[y * n + x][3] = 0;
        }
    }
    f.pin_landmarks([(f.origin + Vec2::splat(102.0) * TEXEL, 5000.0)], 1000.0);
    let (s, h) = f.height_level(2);
    let s = s as usize;
    assert_eq!(h[25 * s + 25], 10.0, "the dry corner");
    assert_eq!(h[25 * s + 26], 0.0, "the water corner");
}
