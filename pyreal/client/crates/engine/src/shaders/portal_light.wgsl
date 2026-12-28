// Portal space without the march (`portal_light.rs`, a trial behind `diagnose.txt`): the tube's
// walls and its veil are meshes of rings along the spine, so a pixel is given where its ray meets
// them; their patterns are read from a baked noise; the flying lights are cards. The world's last
// picture, the rim, the streaks and the flash are laid over as `portal.wgsl` draws them.

struct Portal {
    eye: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    fwd: vec4<f32>,
    path_a: vec4<f32>,
    path_f: vec4<f32>,
    path_p: vec4<f32>,
    shape: vec4<f32>,
    deep: vec4<f32>,
    streak: vec4<f32>,
    spark: vec4<f32>,
    glow: vec4<f32>,
    light: vec4<f32>,
    hole: vec4<f32>,
    warp: vec4<f32>,
    view: vec4<f32>,
    motes: array<vec4<f32>, 12>,
    trails: array<vec4<f32>, 12>,
}

@group(0) @binding(0) var<uniform> P: Portal;
@group(0) @binding(1) var world_tex: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;
// The baked noise: r a three-octave noise eight cells a side, g and b one octave of sixteen, a
// another three-octave one; it repeats both ways.
@group(0) @binding(3) var noise_tex: texture_2d<f32>;
@group(0) @binding(4) var rep: sampler;

const PI: f32 = 3.14159265;
const TAU: f32 = 6.2831853;
const FAR: f32 = 420.0;
const MOTES: u32 = 12u;
// The nearest and farthest the meshes are drawn, metres.
const NEAR: f32 = 0.1;
const DEEP: f32 = 4000.0;
// Where the veil hangs, over the tube's radius.
const VEIL_AT: f32 = 0.7;
// How far out a flying light's card reaches, in its own sizes; and for instances from MOTES on,
// which keep the faintest of its halo as the march draws it.
const MOTE_CUT: f32 = 16.0;
const MOTE_WIDE: f32 = 56.0;

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn spine(z: f32) -> vec2<f32> {
    return vec2<f32>(
        P.path_a.x * sin(z * P.path_f.x + P.path_p.x) + P.path_a.y * sin(z * P.path_f.y + P.path_p.y),
        P.path_a.z * sin(z * P.path_f.z + P.path_p.z) + P.path_a.w * sin(z * P.path_f.w + P.path_p.w),
    );
}

// How fast the spine moves across for each metre along.
fn spine_slope(z: f32) -> vec2<f32> {
    return vec2<f32>(
        P.path_a.x * P.path_f.x * cos(z * P.path_f.x + P.path_p.x) + P.path_a.y * P.path_f.y * cos(z * P.path_f.y + P.path_p.y),
        P.path_a.z * P.path_f.z * cos(z * P.path_f.z + P.path_p.z) + P.path_a.w * P.path_f.w * cos(z * P.path_f.w + P.path_p.w),
    );
}

fn radius(z: f32) -> f32 {
    return P.shape.x * (1.0 + P.shape.y * sin(z * P.shape.z + P.shape.w));
}

fn radius_slope(z: f32) -> f32 {
    return P.shape.x * P.shape.y * P.shape.z * cos(z * P.shape.z + P.shape.w);
}

// A point of the tube's frame on the screen, as `portal.wgsl`'s rays leave the eye.
fn project(world: vec3<f32>) -> vec4<f32> {
    let rel = world - P.eye.xyz;
    let w = dot(rel, P.fwd.xyz);
    return vec4<f32>(dot(rel, P.right.xyz) / P.right.w, dot(rel, P.up.xyz) / P.up.w, (w - NEAR) * DEEP / (DEEP - NEAR), w);
}

// The glow of the tube's core along a view that ends `t` metres off: the march's sum, taking the
// view to leave the spine evenly on its way to the wall, with what its long first steps add.
fn mist(t: f32) -> f32 {
    let fall = 0.6 * P.shape.x / max(t, 1.0) + 0.012;
    return (1.0 - exp(-fall * t)) / fall + P.shape.x * (0.35 + 0.18 * exp(-t / (3.0 * P.shape.x)));
}

// The light at the end seen along `rd`, where nothing stands before it nearer than `reach`.
fn end_light(rd: vec3<f32>, reach: f32) -> vec3<f32> {
    let to = P.light.xyz - P.eye.xyz;
    let along = dot(to, rd);
    if (along <= 0.0 || along >= reach) {
        return vec3<f32>(0.0);
    }
    let miss = length(to - rd * along);
    let wide = P.light.w;
    return P.glow.rgb * P.glow.w * (exp(-miss * miss / (wide * wide)) * 6.0 + exp(-miss / (wide * 6.0)) * 0.15);
}

// A ridge of the noise: brightest where it crosses its middle. The baked noise strays farther
// from its middle than the march's, so it is drawn in to give as many ridges.
fn crest(x: f32) -> f32 {
    let n = 1.0 - abs(x * 2.0 - 1.0) * 0.74;
    return n * n;
}

struct TubeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // Its angle round the tube, and the wall's own way out there.
    @location(1) angle: f32,
    @location(2) out_way: vec3<f32>,
    // The flying lights' glow on the wall.
    @location(3) glow: f32,
}

// A ring's point: `at` its metres ahead of the eye and its angle round. Instance 1 is the veil.
@vertex
fn vs_tube(@location(0) at: vec2<f32>, @builtin(instance_index) inst: u32) -> TubeOut {
    let z = P.eye.z + at.x;
    let share = select(1.0, VEIL_AT, inst == 1u);
    let round = vec2<f32>(cos(at.y), sin(at.y));
    let world = vec3<f32>(spine(z) + radius(z) * share * round, z);
    var glow = 0.0;
    for (var i = 0u; i < MOTES; i = i + 1u) {
        let d = world - P.motes[i].xyz;
        glow = glow + P.trails[i].w * 0.3 / (dot(d, d) + 3.0);
    }
    var o: TubeOut;
    o.clip = project(world);
    o.world = world;
    o.angle = at.y;
    o.out_way = vec3<f32>(round, -(dot(spine_slope(z), round) + radius_slope(z) * share));
    o.glow = glow;
    return o;
}

@fragment
fn fs_wall(in: TubeOut) -> @location(0) vec4<f32> {
    let time = P.eye.w;
    let spin = P.deep.w;
    let rel = in.world - P.eye.xyz;
    let t = length(rel);
    let rd = rel / max(t, 1e-3);
    // Each tunnel's own pattern.
    let v = in.world.z + P.path_p.y * 157.0;
    let turn = (in.angle + (v * 0.04 + time * 0.5) * spin) / TAU;
    let n = textureSample(noise_tex, rep, vec2<f32>(turn, (v * 0.03 - time * 0.2) / 8.0)).r * 0.875;
    let at = vec2<f32>(turn + n * 0.056, (v * 0.018 - time * 0.35) / 16.0 - n * 0.056);
    let r = 0.6 * crest(textureSample(noise_tex, rep, at).g)
        + 0.27 * crest(textureSample(noise_tex, rep, at * 2.0 + vec2<f32>(0.37, 0.61)).b)
        + 0.1215 * crest(textureSample(noise_tex, rep, at * 4.0 + vec2<f32>(0.11, 0.83)).g);
    // Stretched about its middle: the layered noise keeps nearer it than one octave does.
    let hue = (textureSample(noise_tex, rep, vec2<f32>(turn + 0.5, (v * 0.008 + time * 0.05) / 8.0)).a - 0.5) * 1.6 + 0.5;
    if (t > FAR) {
        discard;
    }
    let filaments = pow(clamp(r, 0.0, 1.0), 9.0);
    // The walls drift between their own colour and a paler one.
    let alt = P.streak.rgb * length(P.deep.rgb) * 0.9;
    let deep = mix(P.deep.rgb, alt, smoothstep(0.35, 0.75, hue));
    var col = deep * (0.15 + 1.6 * n * n) + P.streak.rgb * filaments * P.streak.w;
    // Bands round the tube, for the speed.
    let band = pow(max(0.5 + 0.5 * cos(v * (TAU / 18.0)), 0.0), 30.0);
    col = col + P.streak.rgb * band * 0.35 * (0.4 + n);
    // Sparks stuck to the wall, twinkling.
    let cell = vec2<f32>(floor(in.angle * 7.0), floor(v / 2.5));
    let h = hash2(cell);
    if (h > 1.0 - P.spark.w) {
        let f = vec2<f32>(fract(in.angle * 7.0), fract(v / 2.5)) - 0.5;
        let tw = 0.5 + 0.5 * sin(time * 9.0 + h * 60.0);
        col = col + P.spark.rgb * exp(-dot(f, f) * 60.0) * (2.0 + 6.0 * tw);
    }
    // Grazing walls catch more of the light.
    let across = in.out_way.xy / max(length(in.out_way.xy), 1e-3);
    col = col * (0.55 + 0.9 * (1.0 - abs(dot(rd.xy, across))));
    // The light at the end washes the walls near it, and the flying lights those they pass.
    let near = exp(-abs(in.world.z - P.light.z) / 45.0) * P.glow.w;
    col = col + P.glow.rgb * P.deep.rgb * near * 3.0 + P.spark.rgb * in.glow;
    // Far walls fade to the tunnel's own haze.
    col = mix(col, P.deep.rgb * 0.35, 1.0 - exp(-t * 0.006));
    col = col + P.streak.rgb * mist(t) * 0.003 + end_light(rd, t);
    return vec4<f32>(col * P.fwd.w, 1.0);
}

// The veil's wisps, where a view first leaves it: laid over what is behind by its cover.
@fragment
fn fs_veil(in: TubeOut) -> @location(0) vec4<f32> {
    let time = P.eye.w;
    let spin = -P.deep.w;
    let turn = (in.angle + (in.world.z * 0.06 + time * 0.9) * spin) / TAU;
    // Drawn in toward its middle, to give as many wisps as the march's noise.
    let n = ((textureSample(noise_tex, rep, vec2<f32>(turn, (in.world.z * 0.025 - time * 0.5) / 8.0)).a - 0.5) * 0.78 + 0.5) * 0.875;
    // Only where the view goes out through it: where it comes back in is past the first.
    if (dot(in.world - P.eye.xyz, in.out_way) <= 0.0) {
        discard;
    }
    let w = smoothstep(0.45, 0.85, n);
    return vec4<f32>(mix(P.deep.rgb * 2.0, P.streak.rgb * 0.5, w * w) * (0.5 + w) * P.fwd.w, w * 0.5);
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// The whole screen, behind everything.
@vertex
fn vs_back(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: VsOut;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 1.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

// The whole screen, before everything.
@vertex
fn vs_over(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: VsOut;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

// The far haze where no wall stands, with the light at the end.
@fragment
fn fs_back(in: VsOut) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let rd = normalize(P.fwd.xyz + ndc.x * P.right.w * P.right.xyz + ndc.y * P.up.w * P.up.xyz);
    let col = P.deep.rgb * 0.35 + P.streak.rgb * mist(FAR) * 0.003 + end_light(rd, 1e9);
    return vec4<f32>(col * P.fwd.w, 1.0);
}

struct MoteOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) index: u32,
    @location(2) @interpolate(flat) cut: f32,
}

// A flying light's card, facing the eye about the middle of its trail.
@vertex
fn vs_mote(@builtin(vertex_index) vi: u32, @builtin(instance_index) inst: u32) -> MoteOut {
    let i = inst % MOTES;
    let cut = select(MOTE_CUT, MOTE_WIDE, inst >= MOTES);
    let a = P.motes[i].xyz;
    let b = P.trails[i].xyz;
    let mid = (a + b) * 0.5;
    let to = mid - P.eye.xyz;
    let d = max(length(to), 1e-3);
    let dir = to / d;
    let s = max(P.motes[i].w, d * P.view.w * 1.2);
    let reach = length(b - a) * 0.5 + cut * s;
    let right = normalize(cross(dir, P.up.xyz));
    let up = cross(right, dir);
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let q = corners[vi];
    let world = mid + (right * q.x + up * q.y) * reach;
    var o: MoteOut;
    o.clip = project(world);
    o.world = world;
    o.index = i;
    o.cut = cut;
    // Gone only where the whole card is behind the eye: the exit's wide view sees lights beside it.
    if (P.trails[i].w <= 0.0 || dot(to, P.fwd.xyz) < -reach) {
        o.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return o;
}

// The light: a glowing point drawn out along where it was a moment ago, added.
@fragment
fn fs_mote(in: MoteOut) -> @location(0) vec4<f32> {
    let k = P.trails[in.index].w;
    let ro = P.eye.xyz;
    let rd = normalize(in.world - ro);
    let a = P.motes[in.index].xyz;
    let ab = P.trails[in.index].xyz - a;
    let w0 = ro - a;
    let b = dot(rd, ab);
    let c = dot(ab, ab);
    let denom = c - b * b;
    var u = 0.0;
    if (denom > 1e-6) {
        u = clamp((dot(ab, w0) - b * dot(rd, w0)) / denom, 0.0, 1.0);
    }
    let q = a + ab * u;
    let along = dot(q - ro, rd);
    if (along <= 0.2) {
        discard;
    }
    let miss = length(ro + rd * along - q);
    // Never smaller than about a pixel, its light kept the same.
    let size = P.motes[in.index].w;
    let s = max(size, along * P.view.w * 1.2);
    let keep = (size * size) / (s * s);
    let x = miss * miss / (s * s);
    let fade = 1.0 - smoothstep(0.5, 1.0, x / (in.cut * in.cut));
    let col = P.spark.rgb * (exp(-x) * 14.0 + 0.3 / (1.0 + x * 0.6))
        + vec3<f32>(1.0, 0.85, 1.0) * exp(-x * 4.0) * 6.0;
    return vec4<f32>(col * k * keep * fade * P.fwd.w, 0.0);
}

// What the tone map makes of an HDR value, undone.
fn unmap(c: vec3<f32>) -> vec3<f32> {
    return -log(vec3<f32>(1.0) - min(c, vec3<f32>(0.996)));
}

fn world_at(uv: vec2<f32>) -> vec3<f32> {
    return unmap(textureSampleLevel(world_tex, lin, uv, 0.0).rgb);
}

// Fast lines streaming out from where the tunnel goes.
fn streaks(ndc: vec2<f32>, centre: vec2<f32>) -> f32 {
    let d = (ndc - centre) * vec2<f32>(P.view.x, 1.0);
    let r = length(d);
    let a = atan2(d.y, d.x);
    let bins = 240.0;
    let b = floor((a + PI) / TAU * bins);
    let h = hash2(vec2<f32>(b, 7.0));
    if (h < 0.55) {
        return 0.0;
    }
    let across = abs(fract((a + PI) / TAU * bins) - 0.5);
    let s = fract(log(r + 0.02) * 1.4 - P.eye.w * (0.6 + h * 1.2) * (P.warp.z / 60.0) + h * 13.0);
    let line = smoothstep(0.0, 0.05, s) * (1.0 - smoothstep(0.08, 0.22, s));
    return line * (1.0 - smoothstep(0.15, 0.5, across)) * smoothstep(0.1, 0.9, r) * (h - 0.55) * 2.2;
}

// Laid over the tunnel: its streaks, the world's last picture round the hole as it opens, the
// burning rim and the flash. Its alpha is how much of the tunnel it hides.
@fragment
fn fs_over(in: VsOut) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let aspect = P.view.x;
    let span = length(vec2<f32>(aspect, 1.0));
    let side = P.hole.w;
    let off = (ndc - P.hole.xy) * vec2<f32>(aspect, 1.0) / span;
    let r = length(off);
    let h = P.hole.z;
    let edge = 0.015 + 0.03 * h;
    let ang = atan2(off.y, off.x);
    var world = 0.0;
    if (side > 0.5) {
        world = smoothstep(h - edge, h + edge, r);
    }
    var col = P.streak.rgb * streaks(ndc, P.hole.xy) * P.warp.w * P.fwd.w * (1.0 - world);
    if (world > 0.001) {
        // The world near the rim is wound round, and pushed out as the hole opens.
        let wind = P.warp.x * exp(-max(r - h, 0.0) * 3.5);
        let src_r = max(r - h, 0.0) / (1.0 - 0.5 * min(h, 1.0));
        let a2 = ang + wind;
        let src = P.hole.xy + vec2<f32>(cos(a2), sin(a2)) * src_r * span / vec2<f32>(aspect, 1.0);
        let uv = vec2<f32>(src.x * 0.5 + 0.5, 0.5 - src.y * 0.5);
        var w = P.glow.rgb * P.glow.w * 2.0;
        if (P.view.y > 0.5) {
            let pull = clamp(abs(wind) * 0.003, 0.0, 0.004);
            let dir = normalize(off + vec2<f32>(1e-4, 0.0)) * pull;
            w = vec3<f32>(world_at(uv + dir).r, world_at(uv).g, world_at(uv - dir).b);
        }
        col = col + w * world;
    }
    // The rim burns where the two meet.
    if (abs(side) > 0.5) {
        let ragged = (textureSampleLevel(noise_tex, rep, vec2<f32>(ang / TAU, P.eye.w * 2.5 / 16.0), 0.0).g - 0.5) * edge * 2.7;
        let x = (r - h - ragged) / edge;
        col = col + (P.streak.rgb * 3.0 * exp(-x * x * 4.0) + P.spark.rgb * 0.35 * exp(-x * x * 0.35)) * P.view.z;
    }
    col = col + (P.glow.rgb + P.streak.rgb) * 0.5 * P.warp.y;
    return vec4<f32>(col, world);
}
