// The light air's apply pass: the air's fog worked out for each pixel in closed form, with no
// volume. The air thins with height by an exponential, so the fog between the eye and a pixel has
// an exact sum; the sun's light in it is the same all along a view line, so what it scatters
// toward the eye has one too. The gathered picture gives the streaks and how much of the sun
// reaches the near air.

struct AirParams {
    density: vec4<f32>,
    slices: vec4<f32>,
    more: vec4<f32>,
    shafts: vec4<f32>,
    streaks: vec4<f32>,
    mist: vec4<f32>,
}

@group(1) @binding(0) var la_gathered: texture_2d<f32>;
@group(1) @binding(1) var la_linear: sampler;
@group(1) @binding(2) var la_depth: texture_depth_2d;
@group(1) @binding(3) var<uniform> fog: AirParams;

// As the froxels' were (`air_volume.wgsl`).
const NIGHT_AIR: f32 = 3.0 / 18.0;
const SHAFT_FORWARD: f32 = 0.75;
// The depth a view line is measured at, metres: well out, for exactness.
const FAR_POINT: f32 = 64.0;

struct LightAirIn {
    @builtin(position) pos: vec4<f32>,
    // How much of the air round the eye stands in shade.
    @location(0) @interpolate(flat) shade: f32,
}

@vertex
fn vs_air_light(@builtin(vertex_index) i: u32) -> LightAirIn {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: LightAirIn;
    out.pos = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.shade = textureLoad(la_gathered, vec2<i32>(0, 0), 0).a;
    return out;
}

// Henyey-Greenstein's phase.
fn phase(cos_t: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (12.566371 * pow(max(1.0 + g2 - 2.0 * g * cos_t, 1e-4), 1.5));
}

// The sum of exp(-(u + rz s) / h) over s from nought to `len`, where neither end is below nought.
fn thinning(u: f32, rz: f32, len: f32, h: f32) -> f32 {
    let x = rz * len / h;
    if (abs(x) < 1e-3) {
        return len * exp(-u / h);
    }
    return (exp(-u / h) - exp(-(u + rz * len) / h)) * len / x;
}

// The sum of exp(-max(u + rz s, 0) / h) over s from nought to `len`: a layer at full thickness
// below its level and thinning above it, crossed by a view line that starts `u` above the level
// and climbs `rz` a metre.
fn layer(u: f32, rz: f32, len: f32, h: f32) -> f32 {
    if (len <= 0.0) {
        return 0.0;
    }
    if (abs(rz) * len < 1e-4) {
        return len * exp(-max(u, 0.0) / h);
    }
    let cross = clamp(-u / rz, 0.0, len);
    if (rz > 0.0) {
        // Below the level as far as `cross`, thinning from there on.
        return cross + thinning(max(u + rz * cross, 0.0), rz, len - cross, h);
    }
    // Thinning down to the level at `cross`, at full thickness below it.
    return thinning(max(u, 0.0), rz, cross, h) + (len - cross);
}

// The mean of the shafts' share (one near the eye, fading out between `a` and `b`) from `a` to `x`.
fn near_mean(x: f32, a: f32, b: f32) -> f32 {
    let t = clamp((x - a) / max(b - a, 1e-3), 0.0, 1.0);
    if (t < 1e-4) {
        return 1.0;
    }
    return 1.0 - t * t + 0.5 * t * t * t;
}

// The streaks at `uv` and how much of the sun reaches the near air there, from the nine cells
// round it: the streaks smoothed (the cells' noise evens out over nine), the sun's share favouring
// the cells whose surface is as far as this pixel's (`reach` metres), so a leaf does not take the
// sky's.
fn gathered_at(uv: vec2<f32>, reach: f32) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(la_gathered));
    let at = uv * size;
    let mid = floor(at);
    let f = at - mid;
    // A smooth bell over three cells each way.
    var bell = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    var streak = 0.0;
    var sum = 0.0;
    var weight = 0.0;
    for (var k = 0; k < 9; k++) {
        let o = vec2<i32>(k % 3, k / 3);
        let cell = vec2<i32>(clamp(mid + vec2<f32>(o) - 1.0, vec2<f32>(0.0), size - 1.0));
        let g = textureLoad(la_gathered, cell, 0);
        let across = bell[o.x].x * bell[o.y].y;
        streak += g.r * across;
        let w = (across + 0.02) / (0.05 + abs(g.b - reach) / max(reach, 1.0));
        sum += g.g * w;
        weight += w;
    }
    return vec2<f32>(streak, sum / weight);
}

@fragment
fn fs_air_light(in: LightAirIn) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let size = vec2<f32>(textureDimensions(la_depth));
    let uv = in.pos.xy / size;
    let depth = textureLoad(la_depth, px, 0);
    let a = fog.slices;
    let eye = frame.camera.xyz;
    // The view line, and its metres for each metre of depth: the fog goes by the true distance.
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let h1 = frame.inv_view_proj * vec4<f32>(ndc, fog.more.x / FAR_POINT, 1.0);
    let along = h1.xyz / h1.w - eye;
    let line = normalize(along);
    let per = length(along) / FAR_POINT;
    let cos_t = dot(line, frame.sun_dir.xyz);
    // The sky's pixels take the whole reach, but by a low sun only the shafts' near part.
    let low_sun = 1.0 - clamp(frame.sun_dir.z / 0.5, 0.0, 1.0);
    let low = smoothstep(0.0, 0.3, low_sun);
    let sky_reach = mix(a.y, 0.3 * fog.shafts.w, frame.sun_dir.w * low);
    let surface = fog.more.x / depth * per;
    let d = min(select(sky_reach, surface, depth > 0.0), a.y);

    let shafts_reach = min(select(fog.shafts.w, surface, depth > 0.0), fog.shafts.w);
    let gathered = gathered_at(uv, shafts_reach);
    let streak = gathered.x;
    let near_sun = gathered.y;
    let sun = frame.sun_light.rgb;
    let sky = frame.sky_light.rgb * fog.more.z * mix(NIGHT_AIR, 1.0, frame.sun_dir.w);
    let most = fog.shafts.z * (1.0 + fog.shafts.x * low_sun) * (1.0 + fog.shafts.y * in.shade);
    let day = mix(1.0, most, low);
    let clear = 1.0 - fog.streaks.y * frame.sun_dir.w * (1.0 - smoothstep(0.3, 0.9, frame.sun_dir.z));
    let base = phase(cos_t, a.w);
    let shaft = (day - 1.0) * frame.sun_dir.w / clear * phase(cos_t, SHAFT_FORWARD);

    // Three stretches: the shafts' whole share, their fading share, and the air past them.
    var ends = array<f32, 4>(0.0, 0.5 * fog.shafts.w, fog.shafts.w, a.y);
    var scattered = vec3<f32>(0.0);
    var through = 1.0;
    for (var k = 0; k < 3; k++) {
        let start = ends[k];
        let to = min(ends[k + 1], d);
        let len = to - start;
        if (len <= 0.0) {
            break;
        }
        let air = fog.density.x * clear * layer(eye.z - fog.density.w + line.z * start, line.z, len, fog.density.z);
        let mist = fog.streaks.z * layer(eye.z - fog.streaks.w + line.z * start, line.z, len, fog.mist.w);
        let depth_here = air + mist;
        let t = exp(-depth_here);
        var near = 1.0;
        var reaches = near_sun;
        if (k == 1) {
            near = near_mean(to, start, ends[2]);
        } else if (k == 2) {
            near = 0.0;
            reaches = 1.0;
        }
        let lit_air = sun * (base + shaft * near) * reaches * fog.density.y + sky * 0.5;
        let lit_mist = (sun * 0.0795775 * reaches + sky) * fog.mist.rgb;
        let lit = (lit_air * air + lit_mist * mist) / max(depth_here, 1e-9);
        scattered += through * lit * (1.0 - t);
        through *= t;
    }
    let laid = fog.more.w;
    let strength = fog.streaks.x * frame.sun_dir.w * mix(0.2, 1.0, low);
    let streaked = sun * (streak * strength);
    // Added in the frame's exposure: the HDR target is drawn pre-exposed.
    return vec4<f32>(min((scattered + streaked) * laid * pre_exposure(), vec3<f32>(HDR_MOST)), mix(1.0, through, laid));
}
