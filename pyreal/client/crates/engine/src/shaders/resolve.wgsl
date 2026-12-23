// The temporal resolve: each frame is drawn a fraction of a pixel off the last (eight Halton
// offsets) and laid into a history at the output's size, followed there by each surface's motion,
// held to the colours round it, and dropped where the surface was hidden last frame (none of the
// materials round it was there then, or something that moves has left it) or left the screen. At a render scale under one this rebuilds the
// picture at the output's size; at one it is the anti-aliasing. Ported from render-hifi's
// `fs_upscale`. The spatial path enlarges the picture along its edges (EASU) instead.

struct Resolve {
    // The drawn picture's size and its reciprocal.
    input: vec4<f32>,
    // The output's size and its reciprocal.
    output: vec4<f32>,
    // xy: this frame's jitter, normalised device coordinates; z: 1 when the history may be used;
    // w: the share of the current frame while nothing moves.
    jitter: vec4<f32>,
    // x: the share at and past `y` pixels of motion; z: 1 when last frame's materials are this
    // size and can reject the history; w unused.
    tune: vec4<f32>,
    // This frame's unjittered device coordinates and depth to last frame's clip space.
    reproject: mat4x4<f32>,
}

@group(0) @binding(0) var current: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var motion: texture_2d<f32>;
@group(0) @binding(3) var ids: texture_2d<u32>;
@group(0) @binding(4) var prev_ids: texture_2d<u32>;
@group(0) @binding(5) var history: texture_2d<f32>;
@group(0) @binding(6) var lin: sampler;
@group(0) @binding(7) var<uniform> rs: Resolve;
// How much of each drawn pixel is of this frame alone (rain, sparks, foam), 0..1.
@group(0) @binding(8) var reactive: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * c.r - 0.5 * c.b,
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b,
    );
}

fn from_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

// The brightest the drawn target holds (common.wgsl's HDR_MOST).
const HDR_LIMIT: f32 = 60000.0;

// A colour drawn into 0..1 by its brightest channel (Lottes's), so one pixel far past white
// weighs in the blend as a white one and cannot hold the history's box open; and back.
fn squash(c: vec3<f32>) -> vec3<f32> {
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}

fn unsquash(c: vec3<f32>) -> vec3<f32> {
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 1.0 / HDR_LIMIT);
}

fn inside(p: vec2<i32>) -> vec2<i32> {
    return clamp(p, vec2<i32>(0), vec2<i32>(rs.input.xy) - vec2<i32>(1));
}

// How far the surface at drawn pixel `p` moved since last frame, in texture coordinates, this
// frame's place less the last's: its own where it drew one, else the camera's (the sky).
fn motion_at(p: vec2<i32>) -> vec2<f32> {
    let d = textureLoad(depth, p, 0);
    if (d > 0.0) {
        return textureLoad(motion, p, 0).xy;
    }
    let uv = (vec2<f32>(p) + vec2<f32>(0.5)) * rs.input.zw;
    let now = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) - rs.jitter.xy;
    let last = rs.reproject * vec4<f32>(now, 0.0, 1.0);
    if (abs(last.w) <= 1e-9) {
        return vec2<f32>(0.0);
    }
    return (now - last.xy / last.w) * vec2<f32>(0.5, -0.5);
}

// The history at `uv` through a Catmull-Rom filter of five bilinear samples.
fn history_at(uv: vec2<f32>) -> vec4<f32> {
    let texel = rs.output.zw;
    let at = uv * rs.output.xy - vec2<f32>(0.5);
    let base = floor(at);
    let f = at - base;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let o12 = w2 / w12;
    let lo = vec2<f32>(0.5);
    let hi = rs.output.xy - vec2<f32>(0.5);
    let t0 = clamp(base - vec2<f32>(0.5), lo, hi) * texel;
    let t3 = clamp(base + vec2<f32>(2.5), lo, hi) * texel;
    let t12 = clamp(base + vec2<f32>(0.5) + o12, lo, hi) * texel;
    var c = textureSampleLevel(history, lin, vec2<f32>(t12.x, t0.y), 0.0) * (w12.x * w0.y);
    c += textureSampleLevel(history, lin, vec2<f32>(t0.x, t12.y), 0.0) * (w0.x * w12.y);
    c += textureSampleLevel(history, lin, vec2<f32>(t12.x, t12.y), 0.0) * (w12.x * w12.y);
    c += textureSampleLevel(history, lin, vec2<f32>(t3.x, t12.y), 0.0) * (w3.x * w12.y);
    c += textureSampleLevel(history, lin, vec2<f32>(t12.x, t3.y), 0.0) * (w12.x * w3.y);
    let weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(c / max(weight, 1e-4), vec4<f32>(0.0));
}

// `h` brought inside the box `lo`..`hi` along the line toward its middle.
fn clip_into(lo: vec3<f32>, hi: vec3<f32>, h: vec3<f32>) -> vec3<f32> {
    let middle = 0.5 * (hi + lo);
    let half = 0.5 * (hi - lo) + vec3<f32>(1e-5);
    let v = h - middle;
    let units = abs(v / half);
    let most = max(units.x, max(units.y, units.z));
    if (most > 1.0) {
        return middle + v / most;
    }
    return h;
}

// The ids target's bit for something that moves (common.wgsl's ID_MOVES).
const MOVES: u32 = 0x40000000u;

fn id_at(p: vec2<i32>) -> u32 {
    return textureLoad(ids, inside(p), 0).r;
}

// Whether the history at last frame's drawn place `at` (pixels) is of what is round drawn pixel `q`
// now. Something that moves drawn within two pixels of it then and of `q` no more has left it bare.
// Else one material of the four there then must be at `q`, or beside it and moving with it (`moved`):
// under the jitter leaves and what shows between them trade places each frame, where a surface
// uncovered shares none or slides past.
fn was_seen(q: vec2<i32>, at: vec2<f32>, moved: vec2<f32>) -> bool {
    let base = vec2<i32>(floor(at - vec2<f32>(0.5)));
    var was = vec4<u32>(0u);
    var mover = false;
    for (var k = 0; k < 16; k++) {
        let o = vec2<i32>(k & 3, k >> 2u) - vec2<i32>(1);
        let id = textureLoad(prev_ids, inside(base + o), 0).r;
        mover = mover || (id & MOVES) != 0u;
        if (all(o >= vec2<i32>(0)) && all(o <= vec2<i32>(1))) {
            was[o.x + 2 * o.y] = id;
        }
    }
    if (mover) {
        var here = false;
        for (var k = 0; k < 25 && !here; k++) {
            here = (id_at(q + vec2<i32>(k % 5, k / 5) - vec2<i32>(2)) & MOVES) != 0u;
        }
        if (!here) {
            return false;
        }
    }
    if (any(was == vec4<u32>(id_at(q)))) {
        return true;
    }
    for (var k = 0; k < 9; k++) {
        let p = inside(q + vec2<i32>(k % 3, k / 3) - vec2<i32>(1));
        let apart = length((motion_at(p) - moved) * rs.input.xy);
        if (apart < 0.5 && any(was == vec4<u32>(id_at(p)))) {
            return true;
        }
    }
    return false;
}

// The blend at the output's size: the drawn pixels round where an output pixel falls, weighted by
// how near their jittered samples stand, and the history followed to it. The current frame's
// share goes by how near its nearest sample stood, so the history fills over the jitter's
// sequence, and is at least what the reactive mask says. Written with the frames' worth it holds
// in `w`.
@fragment
fn fs_temporal(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let drawn = rs.input.xy;
    let uv = p.xy * rs.output.zw;
    let at = uv * drawn;
    let shift = vec2<f32>(-rs.jitter.x, rs.jitter.y) * drawn * 0.5;
    let middle = vec2<i32>(floor(at - shift));
    let per_drawn = rs.output.xy / drawn;
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    var alone = 0.0;
    var hit = 0.0;
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);
    var lo = vec3<f32>(1e9);
    var hi = vec3<f32>(-1e9);
    var nearest = -1.0;
    var nearest_at = middle;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = inside(middle + vec2<i32>(x, y));
            let c = to_ycocg(squash(textureLoad(current, q, 0).rgb));
            let off = vec2<f32>(q) + vec2<f32>(0.5) + shift - at;
            let w = exp(-2.29 * dot(off, off));
            sum += c * w;
            weight += w;
            alone += textureLoad(reactive, q, 0).r * w;
            let o = off * per_drawn;
            hit = max(hit, exp(-2.29 * dot(o, o)));
            m1 += c;
            m2 += c * c;
            lo = min(lo, c);
            hi = max(hi, c);
            // Reverse depth: the nearest is the largest.
            let d = textureLoad(depth, q, 0);
            if (d > nearest) {
                nearest = d;
                nearest_at = q;
            }
        }
    }
    let centre = sum / max(weight, 1e-4);
    let moved = motion_at(nearest_at);
    let last = uv - moved;
    var kept = rs.jitter.z;
    if (any(last < vec2<f32>(0.0)) || any(last > vec2<f32>(1.0))) {
        kept = 0.0;
    }
    if (kept > 0.5 && rs.tune.z > 0.5 && nearest > 0.0) {
        let before = vec2<f32>(nearest_at) + vec2<f32>(0.5) - moved * drawn;
        if (!was_seen(nearest_at, before, moved)) {
            kept = 0.0;
        }
    }
    let pixels = length(moved * rs.output.xy);
    let steady = mix(rs.jitter.w, rs.tune.x, clamp(pixels / max(rs.tune.y, 1e-3), 0.0, 1.0));
    let most = 1.0 / max(steady, 1e-3);
    let mean = m1 / 9.0;
    let spread = sqrt(max(m2 / 9.0 - mean * mean, vec3<f32>(0.0)));
    let box_lo = max(lo, mean - spread * 1.25);
    let box_hi = min(hi, mean + spread * 1.25);
    let held = history_at(last);
    let h = clip_into(box_lo, box_hi, to_ycocg(squash(held.rgb)));
    let fresh = clamp(alone / max(weight, 1e-4), 0.0, 1.0);
    let frames = min(held.w, most) * kept * (1.0 - fresh);
    var share = max(hit / max(frames + hit, 1e-4), fresh);
    if (kept < 0.5) {
        share = 1.0;
    }
    let held_now = min(frames + hit, most);
    return vec4<f32>(unsquash(max(from_ycocg(mix(h, centre, share)), vec3<f32>(0.0))), held_now);
}

// The drawn picture enlarged to the output along its edges.
@fragment
fn fs_easu(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let top = vec2<i32>(rs.input.xy) - vec2<i32>(1);
    let at = p.xy * rs.output.zw * rs.input.xy;
    return vec4<f32>(easu(current, at, top, false), 1.0);
}
