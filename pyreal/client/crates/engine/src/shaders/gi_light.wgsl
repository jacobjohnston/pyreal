// The ambient light on a lit point: the probes' bounce and sky light, blended in by how far the
// probes round it are trusted, and the ambient occlusion (half size, read depth-aware).

@group(3) @binding(6) var ao_tex: texture_2d<f32>;
@group(3) @binding(7) var<storage, read> probes: array<Probe>;
@group(3) @binding(8) var<uniform> grid: ProbeGrid;

// The four half-size texels round the pixel being lit: the first, and how much each counts, by its
// nearness and by how like the pixel's its depth is, so nothing crosses an edge. One in all; worked
// out once a pixel, for every half-size picture the lighting reads there.
var<private> half_first: vec2<i32>;
var<private> half_share: vec4<f32>;
var<private> half_known: bool = false;

// `last`: the half-size pictures' last texel.
fn find_half(px: vec2<f32>, last: vec2<i32>) {
    if (half_known) {
        return;
    }
    let h = px * 0.5 - 0.5;
    let f = h - floor(h);
    half_first = vec2<i32>(floor(h));
    let here = textureLoad(g_depth, vec2<i32>(px), 0);
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let t = clamp(half_first + o, vec2<i32>(0), last);
        let dt = textureLoad(g_depth, min(t * 2, vec2<i32>(frame.params.zw) - 1), 0);
        let near = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        half_share[k] = near * exp(-abs(dt - here) / max(here * 0.02, 1e-7)) + 1e-4;
    }
    half_share /= dot(half_share, vec4<f32>(1.0));
    half_known = true;
}

// The half-size `picture` at target pixel `px`, from the four texels round it.
fn half_size(picture: texture_2d<f32>, px: vec2<f32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(picture)) - 1;
    find_half(px, last);
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let t = clamp(half_first + vec2<i32>(k & 1, k >> 1u), vec2<i32>(0), last);
        sum += textureLoad(picture, t, 0) * half_share[k];
    }
    return sum;
}

// The occlusion at target pixel `px`.
fn ambient_occlusion(px: vec2<f32>) -> f32 {
    return half_size(ao_tex, px).r;
}

// The probes' irradiance at `world` on a surface facing `n` (rgb), and how much of it is to be
// trusted (a): trilinear over the eight probes round the point, each weighed by whether it sees
// the point's face and by whether it is trusted. A point in a room (`indoor`) takes none of the
// probes standing outside its walls.
fn probe_light(world: vec3<f32>, n: vec3<f32>, indoor: bool) -> vec4<f32> {
    let p = world + n * 0.3;
    let g = p / grid.spacing.xyz;
    let c0 = vec3<i32>(floor(g));
    let f = g - floor(g);
    let lobe = probe_lobe(n);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    var trust = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let o = vec3<i32>(i32(k & 1u), i32((k >> 1u) & 1u), i32(k >> 2u));
        let cell = c0 + o;
        let rel = cell - grid.base.xyz;
        if (any(rel < vec3<i32>(0)) || any(rel >= vec3<i32>(grid.dims.xyz))) {
            continue;
        }
        // Its light is read only once it is known to count.
        let slot = probe_slot(cell, grid.dims.xyz);
        let state = probes[slot].state;
        if (state.w <= 0.0 || any(vec3<i32>(state.xyz) != cell)) {
            continue;
        }
        let tri = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y))
            * mix(1.0 - f.z, f.z, f32(o.z));
        let to = normalize(vec3<f32>(cell) * grid.spacing.xyz - world);
        let facing = max(dot(to, n) * 0.5 + 0.5, 0.0);
        var trusted = state.w;
        if (indoor) {
            trusted *= probe_inside(probes[slot].life);
            if (trusted <= 0.0) {
                continue;
            }
        }
        let w = tri * (facing * facing + 0.02) * trusted;
        sum += probe_eval(probes[slot].r, probes[slot].g, probes[slot].b, lobe) * w;
        weight += w;
        trust += tri * trusted;
    }
    if (weight <= 0.0) {
        return vec4<f32>(0.0);
    }
    // The grid's last cells fade to the flat sky light, so its edge never shows.
    let rel = (g - vec3<f32>(grid.base.xyz)) / vec3<f32>(grid.dims.xyz);
    let edge = min(min(rel, 1.0 - rel).x, min(rel, 1.0 - rel).y) * f32(grid.dims.x);
    return vec4<f32>(sum / weight, clamp(trust, 0.0, 1.0) * clamp(edge - 0.5, 0.0, 1.0));
}
