//! The light clusters cover the whole target at any size: every pixel's tile is one the clusters
//! hold, past the 4096x2304 the buffers first hold.

use pyreal_engine::renderer::{cluster_bytes, cluster_tiles_for, CLUSTER_TILE, CLUSTER_TILES};

#[test]
fn every_pixel_has_its_cluster_at_5k_and_6k() {
    for (w, h) in [(1280, 720), (4096, 2304), (5120, 2880), (6016, 3384)] {
        let (x, y) = cluster_tiles_for(w, h);
        // The last pixel's tile, as `lamp_light.wgsl`'s `cluster_of` finds it.
        assert!(
            (w - 1) / CLUSTER_TILE < x && (h - 1) / CLUSTER_TILE < y,
            "{w}x{h}: {x}x{y}"
        );
        let (counts, lamps) = cluster_bytes(x * y);
        let (c0, l0) = cluster_bytes(CLUSTER_TILES.0 * CLUSTER_TILES.1);
        eprintln!(
            "{w}x{h}: {x}x{y} tiles, {:.1} MB of clusters ({:+.1} MB on the first size)",
            (counts + lamps) as f64 / 1e6,
            (counts + lamps) as f64 / 1e6 - (c0 + l0) as f64 / 1e6
        );
    }
}

/// The shaders' lamp table is as long as the lamps a frame draws, a bit of a cluster's each.
#[test]
fn the_shaders_hold_every_lamp_of_a_frame() {
    let most = pyreal_engine::lamps::MAX_FRAME_LAMPS;
    let wgsl = pyreal_engine::renderer::source::clusters();
    for held in [
        format!("now: array<LampNow, {most}>"),
        format!("found: array<atomic<u32>, {}>", most / 32),
    ] {
        assert!(wgsl.contains(&held), "{held}");
    }
}

/// The lamps' and the clusters' shaders hold a lamp to the rooms it is given, and to the same reach
/// past a room's walls: a cluster would otherwise leave out a lamp its pixels take.
#[test]
fn the_clusters_and_the_lamps_agree_on_a_lamps_rooms() {
    use pyreal_engine::renderer::source;
    let rooms = format!(
        "j < min(l.rooms_count, {}u)",
        pyreal_engine::lamps::ROOMS_PER_LAMP
    );
    let slack = |wgsl: &str, name: &str| {
        let (_, rest) = wgsl.split_once(name).expect("the slack");
        rest.split_once(';').expect("its end").0.to_owned()
    };
    let (clusters, lighting) = (source::clusters_by_room(), source::split(true));
    assert!(clusters.contains(&rooms));
    for wgsl in [
        &lighting,
        &source::lighting(),
        &source::lighting_dry(),
        &source::forward(),
    ] {
        assert!(wgsl.contains(&rooms));
    }
    assert_eq!(
        slack(&clusters, "const CLUSTER_SLACK: f32 = "),
        slack(&lighting, "const ROOM_SLACK: f32 = ")
    );
}

/// No shader runs a lamp loop to a count as it was read: a wrong one would hold a pixel for seconds,
/// and Windows resets a graphics card that stops answering.
#[test]
fn no_lamp_loop_trusts_a_count_it_reads() {
    use pyreal_engine::renderer::source;
    for (name, wgsl) in [
        ("lighting", source::lighting()),
        ("lighting dry", source::lighting_dry()),
        ("lighting split", source::split(true)),
        ("forward", source::forward()),
        ("clusters by room", source::clusters_by_room()),
    ] {
        assert!(!wgsl.contains("j < l.rooms_count"), "{name}");
        for line in wgsl
            .lines()
            .filter(|l| l.contains("cluster_counts[2u + c * 2u]"))
        {
            assert!(
                line.contains("min(cluster_counts[2u + c * 2u], frame.cluster.w)"),
                "{name}: {line}"
            );
        }
    }
    assert!(source::forward().contains("min(cluster_counts[2u + c * 2u], frame.cluster.w)"));
}
