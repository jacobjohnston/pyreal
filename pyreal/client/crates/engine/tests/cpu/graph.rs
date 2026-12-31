//! The frame graph holds together, and a broken one is refused.

use pyreal_engine::graph::{written, GraphDecl, GraphError, PassDecl, PassKind};
use pyreal_engine::renderer::graph_decl;

/// The engine's own graph: the sky's tables, the ground's depth, its pyramid, cull, the cover,
/// G-buffer, the sun's cascades culled and drawn, the weather's shelter map and the roofs in it, the
/// lamps' clusters and shadows, the wet ground, occlusion gathered and blurred, probes, the mirror pixels found and their rays
/// traced, the water's ripples, the clouds, lighting, the mirrors over it, the water's depth, the
/// water, its depth merged into the world's, the rain's puddles, the ice,
/// translucency (sorted, or order-independent and laid over), the rain and snow, the air's
/// froxels and their light laid over, faded bodies drawn see-through, exposure, bloom,
/// tone map, the interface's marks in the world, the temporal resolve or upscale, the world
/// blurred for the UI's see-through grounds and the composite with the UI, in that order.
#[test]
fn the_engines_frame_graph_validates() {
    let g = graph_decl();
    assert_eq!(g.validate(), Ok(()));
    let names: Vec<&str> = g.passes.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        [
            "atmosphere",
            "prepass",
            "hiz",
            "cull",
            "cover",
            "gbuffer",
            "shadow-cull",
            "shadows",
            "shelter",
            "roofs",
            "trails",
            "clusters",
            "lamp-shadows",
            "wet ground",
            "gtao",
            "ao gather",
            "ao blur",
            "probes",
            "mirror find",
            "mirror rays",
            "ripples",
            "clouds",
            "lamp light",
            "lighting",
            "mirrors",
            "water depth",
            "water",
            "water merge",
            "puddles",
            "ice",
            "haze",
            "vapor light",
            "vapor half",
            "translucent",
            "translucent objects",
            "oit",
            "weather",
            "air",
            "air apply",
            "faded depth",
            "faded",
            "exposure",
            "bloom",
            "tonemap",
            "world marks",
            "resolve",
            "ui blur down",
            "ui blur across",
            "ui blur up and down",
            "ui blur 2 stack",
            "ui blur 2 across",
            "ui blur 2 up and down",
            "ui blur 3 stack",
            "ui blur 3 across",
            "ui blur 3 up and down",
            "ui blur 4 stack",
            "ui blur 4 across",
            "ui blur 4 up and down",
            "ui blur 5 stack",
            "ui blur 5 across",
            "ui blur 5 up and down",
            "ui blur 6 stack",
            "ui blur 6 across",
            "ui blur 6 up and down",
            "composite"
        ]
    );
}

fn decl(passes: Vec<PassDecl>) -> GraphDecl {
    GraphDecl {
        passes,
        imported: vec!["scene"],
        exported: vec!["out"],
    }
}

#[test]
fn a_read_nothing_wrote_is_refused() {
    let g = decl(vec![
        PassDecl::new("a", PassKind::Render)
            .reads(&["depth"])
            .writes(&["out"]),
        PassDecl::new("b", PassKind::Render).writes(&["depth"]),
    ]);
    assert_eq!(
        g.validate(),
        Err(GraphError::Unwritten {
            pass: "a",
            resource: "depth"
        })
    );
}

#[test]
fn duplicate_passes_and_unread_writes_are_refused() {
    let dup = decl(vec![
        PassDecl::new("a", PassKind::Compute)
            .reads(&["scene"])
            .writes(&["out"]),
        PassDecl::new("a", PassKind::Render),
    ]);
    assert_eq!(dup.validate(), Err(GraphError::DuplicatePass("a")));
    let unread = decl(vec![PassDecl::new("a", PassKind::Compute)
        .reads(&["scene"])
        .writes(&["junk", "out"])]);
    assert_eq!(unread.validate(), Err(GraphError::Unread("junk")));
}

/// A pass that did nothing keeps an earlier frame's timestamps on Metal: they are not this frame's.
#[test]
fn a_pass_that_wrote_no_timestamps_took_no_time() {
    let before = [[10, 20], [20, 35], [35, 40]];
    let now = [[110, 121], [20, 35], [121, 126]];
    assert_eq!(written(&now, &before), [[110, 121], [0, 0], [121, 126]]);
    assert_eq!(written(&now, &[]), now);
}
