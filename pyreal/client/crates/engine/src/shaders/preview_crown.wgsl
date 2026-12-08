// A preview space's crown smoke (`preview.rs`'s crown pass): the world's crown (`crown.wgsl`)
// marched over the preview's picture, lit by its light and ambient, cut by the depth its bodies
// left (sRGB-encoded numbers, premultiplied).

struct Frame {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // xyz: the eye; w: how many balls.
    camera: vec4<f32>,
    // w: seconds on the space's clock.
    light_dir: vec4<f32>,
    light: vec4<f32>,
    ambient: vec4<f32>,
    // zw: the picture's size.
    params: vec4<f32>,
}

// A ball: centre and reach; strength and age; where its body stands; its picture's colour.
struct CrownRecord {
    at: vec4<f32>,
    look: vec4<f32>,
    body: vec4<f32>,
    tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
// The depth the preview's bodies left.
@group(0) @binding(1) var g_depth: texture_depth_2d;
@group(0) @binding(2) var<storage, read> crown_records: array<CrownRecord>;

// The most balls a pixel's march gathers (the world's smoke's).
const SMOKES_NEAR: u32 = 24u;
// How strong a ball is at full opacity, and the albedo of a black picture's smoke, as the world's.
const PREVIEW_CROWN_STRENGTH: f32 = 2.0;
const PREVIEW_CROWN_DARKEST: f32 = 0.008;
const PREVIEW_CROWN_HUE: f32 = 1.8;
// The share of the light and the ambient it gives back: dark smoke shades itself, as the world's
// does through its own thickness.
const PREVIEW_CROWN_LIT: f32 = 0.25;

fn crown_ball(i: u32) -> vec4<f32> {
    return crown_records[i].at;
}

fn crown_weight(i: u32) -> f32 {
    return PREVIEW_CROWN_STRENGTH * clamp(crown_records[i].look.x, 0.0, 1.0);
}

fn crown_age(i: u32) -> f32 {
    return crown_records[i].look.y;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn crown_encode(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

struct CrownOut {
    @builtin(position) clip: vec4<f32>,
}

@vertex
fn vs_crown(@builtin(vertex_index) vi: u32) -> CrownOut {
    let q = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var out: CrownOut;
    out.clip = vec4<f32>(q * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs_crown(in: CrownOut) -> @location(0) vec4<f32> {
    let px = in.clip.xy;
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let eye = frame.camera.xyz;
    let far = frame.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - eye);
    // Where the view meets the bodies, if it does.
    var wall = 1e9;
    let d = textureLoad(g_depth, vec2<i32>(px), 0);
    if (d < 1.0) {
        let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
        wall = distance(h.xyz / h.w, eye);
    }
    // The balls the view crosses, each as far as its stream may be bent, and the span they cover.
    var near: array<u32, SMOKES_NEAR>;
    var n_near = 0u;
    var lo = 1e9;
    var hi = 0.0;
    var tint = vec3<f32>(0.0);
    var tint_w = 0.0;
    var foot = vec3<f32>(0.0);
    var aged = 0.0;
    let count = u32(frame.camera.w);
    for (var k = 0u; k < count && n_near < SMOKES_NEAR; k++) {
        let b = crown_ball(k);
        let r = b.w + crown_grow(crown_age(k));
        let tc = dot(b.xyz - eye, dir);
        let off = distance(b.xyz, eye + dir * tc);
        if (off < r && tc + r > 0.0) {
            let half = sqrt(r * r - off * off);
            lo = min(lo, tc - half);
            hi = max(hi, tc + half);
            near[n_near] = k;
            n_near++;
            let w = crown_weight(k) * half + 1e-5;
            tint += crown_records[k].tint.rgb * w;
            tint_w += w;
            aged += crown_age(k) * w;
            foot = crown_records[k].body.xyz;
        }
    }
    let t0 = max(lo, 0.0);
    let t1 = min(hi, wall);
    if (n_near == 0u || t1 <= t0) {
        return vec4<f32>(0.0);
    }
    let time = frame.light_dir.w;
    let steps = clamp(i32(ceil((t1 - t0) / CROWN_STEP)), 12, CROWN_STEPS);
    let dt = (t1 - t0) / f32(steps);
    let jitter = fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
    var through = 1.0;
    for (var s = 0; s < steps; s++) {
        let x = eye + dir * (t0 + (f32(s) + jitter) * dt);
        let e = crown_at(x, foot, 0.0, time, aged / max(tint_w, 1e-5), &near, n_near);
        through *= exp(-e * dt);
        if (through < 0.02) {
            break;
        }
    }
    let alpha = 1.0 - through;
    if (alpha < 0.003) {
        return vec4<f32>(0.0);
    }
    // Its picture's colour, its hue deepened as the world's smoke's.
    let hue = pow(tint / max(tint_w, 1e-5), vec3<f32>(0.85));
    let deep = max(mix(vec3<f32>(luma(hue)), hue, PREVIEW_CROWN_HUE), vec3<f32>(0.0));
    let albedo = mix(vec3<f32>(PREVIEW_CROWN_DARKEST), vec3<f32>(1.0), deep);
    let lit = albedo * (frame.ambient.rgb + frame.light.rgb) * PREVIEW_CROWN_LIT;
    return vec4<f32>(crown_encode(lit) * alpha, alpha);
}
