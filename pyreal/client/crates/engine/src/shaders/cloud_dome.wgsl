// The clouds' dome (cloud_dome.rs): clouds.wgsl's march laid into a picture of the whole sky over
// the eye, a slice of it a frame, and each frame's clouds read from two such pictures, the newer
// taking over from the older. Appended to the clouds' module.

struct Dome {
    // x: the first row of this frame's slice; y: the builds laid so far; z: the picture's texels a
    // side; w: how many times the march's steps a texel takes.
    build: vec4<f32>,
    // How far the broken clouds have gone past the eye since each picture was laid, metres: xy the
    // older's, zw the newer's.
    drift: vec4<f32>,
    // The same for the closed sheet.
    sheet_drift: vec4<f32>,
    // How far the eye has moved since each was laid, metres.
    moved: vec4<f32>,
    // xy: how far an ambience's sheet has turned since each was laid, radians; z: how far the newer
    // has taken over from the older, 0 to 1; w: the share of a slice that is what the newer holds.
    turn: vec4<f32>,
    // xy: whether the older and the newer hold clouds fit to show, 1 or 0.
    shown: vec4<f32>,
}

@group(3) @binding(0) var<uniform> dome: Dome;
@group(3) @binding(1) var dome_out: texture_storage_2d<rgba16float, write>;
@group(3) @binding(2) var dome_old: texture_2d<f32>;
@group(3) @binding(3) var dome_new: texture_2d<f32>;
@group(3) @binding(4) var dome_sampler: sampler;
// Beside each picture, how brightly its clouds take a strike's light (`struck_relief`), from
// RELIEF_LEAST up.
@group(3) @binding(5) var relief_out: texture_storage_2d<rgba8unorm, write>;
@group(3) @binding(6) var relief_old: texture_2d<f32>;
@group(3) @binding(7) var relief_new: texture_2d<f32>;

// The least a strike's light is taken by, which the kept share is counted from (clouds.wgsl's
// `lifted`).
const RELIEF_LEAST: f32 = 0.7;

// How far past the horizon's circle the picture reaches (cloud_dome.rs's `RIM`).
const DOME_RIM: f32 = 1.02;

// A slice of the picture: each texel's line from the eye, the zenith at its middle and the horizon
// round its rim, marched without the lightning and laid over what the newer picture holds of the
// same clouds, which smooths the steps' grain.
@compute @workgroup_size(8, 8)
fn dome_build(@builtin(global_invocation_id) gid: vec3<u32>) {
    let n = u32(dome.build.z);
    let id = vec2<u32>(gid.x, gid.y + u32(dome.build.x));
    if (any(id >= vec2<u32>(n))) {
        return;
    }
    if (air.cloud.x <= 0.0) {
        textureStore(dome_out, id, vec4<f32>(0.0));
        textureStore(relief_out, id, vec4<f32>(1.0 - RELIEF_LEAST));
        return;
    }
    let c = ((vec2<f32>(id) + 0.5) / f32(n) * 2.0 - 1.0) * DOME_RIM;
    let r2 = dot(c, c);
    let d = vec3<f32>(2.0 * c, 1.0 - r2) / (1.0 + r2);
    // A texel spans less of the sky toward the rim.
    let pixel = 4.0 * DOME_RIM / (f32(n) * (1.0 + r2));
    var laid = marched(d, id, pixel, dome.build.y, dome.build.w, 0.0);
    var relief = struck_relief - RELIEF_LEAST;
    if (dome.turn.w > 0.0) {
        let at = dome_at(d, dome.drift.zw, dome.sheet_drift.zw, dome.moved.zw, dome.turn.y);
        laid = mix(laid, textureSampleLevel(dome_new, dome_sampler, at, 0.0), dome.turn.w);
        relief = mix(relief, textureSampleLevel(relief_new, dome_sampler, at, 0.0).r, dome.turn.w);
    }
    textureStore(dome_out, id, laid);
    textureStore(relief_out, id, vec4<f32>(relief));
}

// Where in a picture the clouds now seen along `d` were laid: `drift` and `sheet_drift` metres on
// since, the eye `moved`, an ambience's sheet `turned`.
fn dome_at(d: vec3<f32>, drift: vec2<f32>, sheet_drift: vec2<f32>, moved: vec2<f32>, turned: f32) -> vec2<f32> {
    let at = d * shell(max(d.z, 0.0), air.cloud.z);
    var shift = mix(drift, sheet_drift, shut());
    let own = air.cloud_sheet.z;
    if (own > 0.0) {
        let middle = air.cloud_vortex.xy - frame.camera.xy;
        let v = at.xy - middle;
        let c = cos(turned);
        let s = sin(turned);
        let wound = middle + vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y) + moved - at.xy;
        shift = mix(shift, wound, own);
    }
    let then = normalize(vec3<f32>(at.xy + shift, at.z));
    return then.xy / (1.0 + then.z) / DOME_RIM * 0.5 + 0.5;
}

// The frame's clouds, read from the dome where the sky shows, with the lightning's light laid on.
@compute @workgroup_size(8, 8)
fn dome_show(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(cloud_out);
    if (any(id.xy >= size)) {
        return;
    }
    let full = vec2<i32>(textureDimensions(g_depth));
    let ratio = vec2<f32>(full) / vec2<f32>(size);
    let base_px = vec2<i32>(vec2<f32>(id.xy) * ratio);
    var open = false;
    for (var dy = -1; dy <= 2; dy++) {
        for (var dx = -1; dx <= 2; dx++) {
            let q = clamp(base_px + vec2<i32>(dx, dy), vec2<i32>(0), full - 1);
            if (textureLoad(g_depth, q, 0) <= 0.0) {
                open = true;
            }
        }
    }
    let px = (vec2<f32>(id.xy) + 0.5) * ratio;
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let d = view_line(ndc + frame.jitter.xy);
    if (!open || air.cloud.x <= 0.0 || d.z < -0.01) {
        textureStore(cloud_out, id.xy, vec4<f32>(0.0));
        return;
    }
    let at_old = dome_at(d, dome.drift.xy, dome.sheet_drift.xy, dome.moved.xy, dome.turn.x);
    let at_new = dome_at(d, dome.drift.zw, dome.sheet_drift.zw, dome.moved.zw, dome.turn.y);
    let was = textureSampleLevel(dome_old, dome_sampler, at_old, 0.0);
    let is = textureSampleLevel(dome_new, dome_sampler, at_new, 0.0);
    var c = mix(was * dome.shown.x, is * dome.shown.y, dome.turn.z);
    if (air.cloud_storm.y > 0.0) {
        // Lightning comes and goes faster than the dome is laid: its light where the line enters,
        // as brightly as the swells there take it.
        let t0 = shell(max(d.z, 0.0), air.cloud.z);
        let struck = luma(air.cloud_sky.rgb) * FLASH_HUE * air.cloud_storm.y * mix(1.0, STRUCK_NIGHT, air.cloud_glow.w);
        let share = vec2<f32>(dome.shown.x * (1.0 - dome.turn.z), dome.shown.y * dome.turn.z);
        let lifted = RELIEF_LEAST + (textureSampleLevel(relief_old, dome_sampler, at_old, 0.0).r * share.x
            + textureSampleLevel(relief_new, dome_sampler, at_new, 0.0).r * share.y) / max(share.x + share.y, 1e-3);
        c = vec4<f32>(c.rgb + struck * struck_at(frame.camera.xy + d.xy * t0) * lifted * c.a * exp(-t0 / air.cloud_march.y), c.a);
    }
    textureStore(cloud_out, id.xy, c);
}
