// The light air's small picture: for each of its cells, how much open sky streaks in from the sun
// on screen, how much of the sun reaches the air between the eye and what the cell shows, and how
// far that is. The apply pass reads it, stretched over the frame.

struct AirParams {
    density: vec4<f32>,
    slices: vec4<f32>,
    more: vec4<f32>,
    shafts: vec4<f32>,
    streaks: vec4<f32>,
    mist: vec4<f32>,
}

@group(1) @binding(0) var lg_shadow: texture_depth_2d;
@group(1) @binding(1) var lg_cmp: sampler_comparison;
@group(1) @binding(2) var lg_depth: texture_depth_2d;
@group(1) @binding(3) var lg_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(4) var<uniform> fog: AirParams;
// The picture gathered the frame before; `fog.more.y` is the share of it kept.
@group(1) @binding(5) var lg_before: texture_2d<f32>;
@group(1) @binding(6) var lg_linear: sampler;

// The streaks, as the froxels' apply pass gathered them.
const STREAK_SAMPLES: i32 = 40;
const STREAK_DECAY: f32 = 0.96;
const STREAK_REACH: f32 = 0.8;
const STREAK_TIGHT: f32 = 10.0;
// The depth a view line is measured at, metres.
const FAR_POINT: f32 = 64.0;
// How many points between the eye and a cell's surface are asked whether the sun reaches them.
const SHAFT_TAPS: i32 = 16;
// How far to each side of a cell's view line its points spread, cells: the leaves' fine shafts
// blur into soft ones, as the froxels' coarse cells blurred them.
const SHAFT_SPREAD: f32 = 2.0;

// How much of the sun reaches `p`, `d` metres from the eye: one compared tap of its cascade.
fn air_sun(p: vec3<f32>, d: f32) -> f32 {
    if ((frame.switches.w & F_SHADOWS) == 0u || d >= frame.cascade_far.w) {
        return 1.0;
    }
    var c = 0u;
    for (var k = 0u; k < 3u; k++) {
        if (d >= frame.cascade_far[k]) {
            c = k + 1u;
        }
    }
    let clip = frame.cascades[c] * vec4<f32>(p, 1.0);
    let lo = vec2<f32>(f32(c & 1u), f32(c >> 1u)) * 0.5;
    let uv = (clip.xy * vec2<f32>(0.5, -0.5) + 0.5) * 0.5 + lo;
    if (any(uv <= lo) || any(uv >= lo + vec2<f32>(0.5)) || clip.z >= 1.0) {
        return 1.0;
    }
    return textureSampleCompareLevel(lg_shadow, lg_cmp, uv, clip.z - frame.cascade_texel[c] / frame.cascade_depth[c]);
}

// How much of the air round the eye stands in shade (the froxels' `eye_shade`).
fn eye_shade() -> f32 {
    var shaded = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let a = f32(k) * 0.7853982;
        let round = frame.camera.xyz + vec3<f32>(cos(a) * 6.0, sin(a) * 6.0, 2.0 + f32(k % 2u) * 4.0);
        shaded += 1.0 - air_sun(round, 6.0);
    }
    return shaded / 8.0;
}

// How much open sky shows at `uv`, the brighter the nearer the sun at `sun`.
fn open_sky(uv: vec2<f32>, sun: vec2<f32>, aspect: f32) -> f32 {
    let size = vec2<f32>(textureDimensions(lg_depth));
    let px = vec2<i32>(clamp(uv, vec2<f32>(0.0), vec2<f32>(0.9999)) * size);
    if (textureLoad(lg_depth, px, 0) > 0.0) {
        return 0.0;
    }
    let off = (uv - sun) * vec2<f32>(aspect, 1.0);
    return exp(-dot(off, off) * STREAK_TIGHT);
}

// The open sky gathered along the line to the sun on screen, before its strength and colour.
fn streaks(uv: vec2<f32>, noise: f32) -> f32 {
    let clip = frame.view_proj * vec4<f32>(frame.sun_dir.xyz, 0.0);
    if (fog.streaks.x * frame.sun_dir.w <= 0.0 || frame.sun_dir.z <= 0.0 || clip.w <= 1e-4) {
        return 0.0;
    }
    let sun = vec2<f32>(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
    let past = max(max(max(-sun.x, sun.x - 1.0), max(-sun.y, sun.y - 1.0)), 0.0);
    let shown = clamp(1.0 - past / 0.5, 0.0, 1.0);
    if (shown <= 0.0) {
        return 0.0;
    }
    let size = vec2<f32>(textureDimensions(lg_depth));
    let aspect = size.x / max(size.y, 1.0);
    let toward = (sun - uv) * STREAK_REACH / f32(STREAK_SAMPLES);
    var at = uv + toward * noise;
    var weight = 1.0;
    var gathered = 0.0;
    for (var i = 0; i < STREAK_SAMPLES; i++) {
        gathered += open_sky(at, sun, aspect) * weight;
        weight *= STREAK_DECAY;
        at += toward;
    }
    return gathered * shown / f32(STREAK_SAMPLES);
}

@compute @workgroup_size(8, 8, 1)
fn gather(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(lg_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let cell = vec2<f32>(id.xy);
    let ign = fract(52.9829189 * fract(dot(cell, vec2<f32>(0.06711056, 0.00583715))));
    let noise = fract(ign + 0.5);
    let full = vec2<f32>(textureDimensions(lg_depth));
    let depth = textureLoad(lg_depth, vec2<i32>(uv * full), 0);
    // Metres along the view line for each metre of depth, measured well out for exactness.
    let h1 = frame.inv_view_proj * vec4<f32>(ndc, fog.more.x / FAR_POINT, 1.0);
    let per = length(h1.xyz / h1.w - frame.camera.xyz) / FAR_POINT;
    // The air's shafts reach `shafts.w` metres; the sun is asked for up to there or the surface.
    let reach = min(select(fog.shafts.w, fog.more.x / depth * per, depth > 0.0), fog.shafts.w);
    var lit = 0.0;
    var asked = 0.0;
    if ((frame.switches.w & F_SHADOWS) != 0u && fog.density.y > 0.0) {
        for (var i = 0; i < SHAFT_TAPS; i++) {
            // Every cell is jittered alike: a cell's own noise would show as dots where the air is
            // thick.
            let d = reach * (f32(i) + 0.5) / f32(SHAFT_TAPS);
            let z = max(d / per, 1e-3);
            // A spiral round the line, the same in every cell.
            let turn = f32(i) * 2.3999632;
            let out = sqrt((f32(i) + 0.5) / f32(SHAFT_TAPS)) * SHAFT_SPREAD * 2.0 / vec2<f32>(size);
            let aside = ndc + vec2<f32>(cos(turn), sin(turn)) * out;
            let h = frame.inv_view_proj * vec4<f32>(aside, fog.more.x / z, 1.0);
            // Nearer air counts more, as the shafts fade out with distance.
            let w = 1.0 - 0.75 * smoothstep(0.5 * fog.shafts.w, fog.shafts.w, d);
            lit += air_sun(h.xyz / h.w, z) * w;
            asked += w;
        }
    }
    var now = vec2<f32>(streaks(uv, noise), select(1.0, lit / max(asked, 1e-6), asked > 0.0));
    // Most of the frame before is kept, read where this cell's view line showed then.
    let was = frame.prev_view_proj * vec4<f32>(h1.xyz / h1.w, 1.0);
    let uv_was = vec2<f32>(was.x / was.w * 0.5 + 0.5, 0.5 - was.y / was.w * 0.5);
    if (was.w > 1e-4 && all(uv_was >= vec2<f32>(0.0)) && all(uv_was <= vec2<f32>(1.0))) {
        now = mix(now, textureSampleLevel(lg_before, lg_linear, uv_was, 0.0).rg, fog.more.y);
    }
    // The first cell carries the shade round the eye, which every pixel shares.
    var shade = 0.0;
    if (id.x == 0u && id.y == 0u) {
        shade = mix(eye_shade(), textureLoad(lg_before, vec2<i32>(0, 0), 0).a, fog.more.y);
    }
    textureStore(lg_out, vec2<i32>(id.xy), vec4<f32>(now, reach, shade));
}
