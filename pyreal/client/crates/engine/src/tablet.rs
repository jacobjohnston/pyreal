//! Android: the G-buffer's and the lighting's shaders as a tablet's GPU runs them. A tiler pays for
//! every branch a large shader holds, taken or not, so the effects a tablet leaves off are compiled
//! out, and an array indexed by the pixel is written as a switch, which its compiler keeps in
//! registers. On an Adreno 750 at 1280 by 800 the G-buffer went from 82 ms to 50, and the lighting
//! from 15.2 to 11.5.
#![cfg(target_os = "android")]

/// What the G-buffer leaves out: relief, the far ground's look, close detail, the ground's large
/// variation and flowing ooze.
const NO_SURFACE: [&str; 5] = ["F_RELIEF", "F_DISTANT", "F_DETAIL", "F_MACRO", "F_OOZE"];
/// What the lighting leaves out: bounced light, ambient occlusion, the sun's shadows, and mirrors
/// and lamp shadows by rays, which the driver has none of.
const NO_LIGHT: [&str; 5] = ["F_GI", "F_AO", "F_SHADOWS", "F_MIRROR_RAYS", "F_LAMP_RAYS"];

/// `common.wgsl`'s `KIND_ROUGHNESS`, by a switch.
const KIND_ROUGH: &str = "
var<private> terrain_cell: u32;
fn kind_rough(k: u32) -> f32 {
    switch k {
        case 0u: { return 0.8; }
        case 1u: { return 0.75; }
        case 2u, 6u: { return 0.7; }
        case 3u: { return 0.35; }
        case 4u, 5u: { return 0.95; }
        case 7u: { return 0.06; }
        case 8u: { return 0.55; }
        case 9u: { return 0.8; }
        case 10u: { return 0.3; }
        case 11u, 12u: { return 0.02; }
        case 13u: { return 0.2; }
        default: { return 0.7; }
    }
}
";

/// `src` with each of `features` never on.
fn without(src: String, features: &[&str]) -> String {
    features
        .iter()
        .fold(src, |s, f| s.replace(&format!("has({f})"), "false"))
}

/// The objects' and the ground's shader.
#[must_use]
pub fn gbuffer(src: String) -> String {
    const ENTRY: &str = "fn fs_terrain(in: VsOut) -> GOut {\n";
    // The ground's layers read from the buffer, not from a copy of the cell indexed by the loop.
    let src = without(src, &NO_SURFACE)
        .replace("cell.layers[k]", "cells[terrain_cell].layers[k]")
        .replace(ENTRY, &format!("{ENTRY}    terrain_cell = in.extra;\n"));
    let mut out = String::with_capacity(src.len() + KIND_ROUGH.len());
    let mut rest = src.as_str();
    while let Some((before, after)) = rest.split_once("KIND_ROUGHNESS[") {
        let Some((kind, after)) = after.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push_str("kind_rough(");
        out.push_str(kind);
        out.push(')');
        rest = after;
    }
    out.push_str(rest);
    out.push_str(KIND_ROUGH);
    crate::ground_bake::with_bake(&out)
}

/// The lighting.
#[must_use]
pub fn lighting(src: String) -> String {
    without(src, &NO_LIGHT)
}
