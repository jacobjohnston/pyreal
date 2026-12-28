// Fogs (`fogs.rs`): a body of haze or gas drawn as one closed-form cloud, and a grate's fume and a
// vent's wisps as one column, the light look beside the sum (`vapour.wgsl`) and the march
// (`puffs.wgsl`).
//
// A body's balls are fitted once a card's corner by one cloud of their weight, middle and spread
// (`fog_of`), or by a column from its lowest ball to its highest (`fog_column`). A pixel crosses
// it in closed form up to what is behind it, worn by a look or two into the baked noise, lit by
// its body's one light: no march and no loop over balls a pixel. A pipeline a kind (`PUFF_ONLY`),
// each holding its own kind's code alone.

// How many spreads out a cloud is drawn, and where its rim starts to fade (each squared below).
const FOG_REACH: f32 = 2.6;
const FOG_RIM: f32 = 1.5;
// How thick a cloud is beside its balls' weight: one even cloud hides more than their lumps.
const FOG_HAZE: f32 = 0.95;
const FOG_GAS: f32 = 0.55;
const FOG_FUME: f32 = 1.6;
// How much stronger a fume's column is taken to be where the noise wears it: its balls are lumps in it.
const FOG_FUME_LUMPS: f32 = 4.0;
// How wide a fume's column is beside its balls' scatter.
const FOG_FUME_WIDE: f32 = 0.6;
// How many of their own spreads above its upper balls' middle a fume's column ends.
const FOG_FUME_TALL: f32 = 1.0;
// A column of wisps: how thick its threads are beside the march's, their sharpness, and how far
// apart along the view its two sheets of them stand, over its spread.
const FOG_WISP: f32 = 0.9;
const FOG_WISP_RIDGE: f32 = 3.4;
// How wide a column of wisps is beside its balls.
const FOG_WISP_WIDE: f32 = 0.5;
// Its threads' share at the vent's mouth, where they run together.
const FOG_WISP_MOUTH: f32 = 0.16;
const FOG_WISP_SHEETS: f32 = 0.7;

struct FogOut {
    @builtin(position) clip: vec4<f32>,
    // Its middle from the eye and spread across; wisps: the column's foot from the eye and spread.
    @location(0) @interpolate(flat) middle: vec4<f32>,
    // Its spread up, how thick it is a metre at its middle, its strength there, its copies; wisps:
    // the column's top from the eye and spread.
    @location(1) @interpolate(flat) shape: vec4<f32>,
    // Its body's lamps' light, and whether it sinks.
    @location(2) @interpolate(flat) lamp: vec4<f32>,
    // Its picture's material, whose colour is its own.
    @location(3) @interpolate(flat) picture: u32,
    // Where its body stands, and its noise's scale.
    @location(4) @interpolate(flat) foot: vec4<f32>,
    // Whether it stands in a room.
    @location(5) @interpolate(flat) room: u32,
    // A column's foot and top: how thick each is a metre (xy) and its strength (zw).
    @location(6) @interpolate(flat) ends: vec4<f32>,
    // How much of the sun reaches its middle.
    @location(7) @interpolate(flat) sunned: f32,
}

// Which of a body's balls a cloud stands for: all of them, gas's heavy balls or its others, or
// those whose middles stand under or over a height.
const FOG_ALL: u32 = 0u;
const FOG_HEAVY: u32 = 1u;
const FOG_REST: u32 = 2u;
const FOG_UNDER: u32 = 3u;
const FOG_OVER: u32 = 4u;

// The cloud standing for those of balls `first`..`first + count` of `kind` that `pick` takes (`cut`:
// the height over the body's foot for the last two): its middle from its body's foot and spread
// across, then its spread up, how thick it is a metre at its middle, its strength there and its
// weight. As heavy as its balls together.
fn fog_of(first: u32, count: u32, kind: u32, pick: u32, cut: f32) -> array<vec4<f32>, 2> {
    let foot = puff_body(first);
    var mass = 0.0;
    var strength = 0.0;
    var mean = vec3<f32>(0.0);
    var wide = 0.0;
    var high = 0.0;
    for (var k = 0u; k < count; k++) {
        let j = first + k;
        if (pick == FOG_HEAVY && !gas_pools(j) || pick == FOG_REST && gas_pools(j)) {
            continue;
        }
        let s = vapour_shape_of(j, kind);
        let t = vapour_thick(j, kind);
        if (s.w <= 0.0 || t.x <= 0.0) {
            continue;
        }
        let p = particles[j];
        let d = vec3<f32>(p.m0.w, p.m1.w, p.m2.w - s.x) - foot;
        if (pick == FOG_UNDER && d.z > cut || pick == FOG_OVER && d.z <= cut) {
            continue;
        }
        let v = s.y * s.y * s.z;
        mass += t.x * v;
        strength += t.y * v;
        mean += d * t.x * v;
        wide += (dot(d.xy, d.xy) * 0.5 + s.y * s.y) * t.x * v;
        high += (d.z * d.z + s.z * s.z) * t.x * v;
    }
    if (mass <= 1e-9) {
        return array<vec4<f32>, 2>(vec4<f32>(0.0), vec4<f32>(0.0));
    }
    mean /= mass;
    let across = sqrt(max(wide / mass - dot(mean.xy, mean.xy) * 0.5, 1e-4));
    let up = sqrt(max(high / mass - mean.z * mean.z, 1e-4));
    let room = across * across * up;
    return array<vec4<f32>, 2>(vec4<f32>(mean, across), vec4<f32>(up, mass / room, strength / room, mass));
}

// A fume's column: the clouds of its lower and its upper balls, split at its middle by weight, as
// `fog_column` gives a vent's.
fn fog_halves(first: u32, count: u32, kind: u32) -> array<vec4<f32>, 3> {
    let whole = fog_of(first, count, kind, FOG_ALL, 0.0);
    var lo = fog_of(first, count, kind, FOG_UNDER, whole[0].z);
    var hi = fog_of(first, count, kind, FOG_OVER, whole[0].z);
    if (lo[1].w <= 0.0) {
        lo = hi;
    }
    if (hi[1].w <= 0.0) {
        hi = lo;
    }
    let base = puff_body(first) - frame.camera.xyz;
    let top = hi[0].xyz + vec3<f32>(0.0, 0.0, hi[1].x * FOG_FUME_TALL);
    return array<vec4<f32>, 3>(vec4<f32>(base + lo[0].xyz, lo[0].w), vec4<f32>(base + top, hi[0].w),
                               vec4<f32>(lo[1].y, hi[1].y, lo[1].z, hi[1].z));
}

// Whether a kind is drawn as a column: a stream that rises from its foot.
fn fog_stands(kind: u32) -> bool {
    return kind == PUFF_WISP || kind == PUFF_FUME;
}

// A column's ends: its lowest and its highest ball, each from the eye with its spread, and how
// thick a metre (xy) and how strong (zw) the column is at each, all its balls laid along it.
fn fog_column(first: u32, count: u32, kind: u32) -> array<vec4<f32>, 3> {
    var lo = vec4<f32>(0.0, 0.0, 1e9, 0.0);
    var hi = vec4<f32>(0.0, 0.0, -1e9, 0.0);
    var ends = vec4<f32>(0.0);
    var laid = 0.0;
    for (var k = 0u; k < count; k++) {
        let b = puff_ball(first + k);
        let t = vapour_thick(first + k, kind);
        if (b.w <= 0.0 || t.x <= 0.0) {
            continue;
        }
        laid += b.w * PUFF_SPREAD * 2.5066283;
        if (b.z < lo.z) {
            lo = vec4<f32>(b.xyz, b.w * PUFF_SPREAD);
            ends = vec4<f32>(t.x, ends.y, t.y, ends.w);
        }
        if (b.z > hi.z) {
            hi = vec4<f32>(b.xyz, b.w * PUFF_SPREAD);
            ends = vec4<f32>(ends.x, t.x, ends.z, t.y);
        }
    }
    // How many of its balls lie over one another along it.
    let over = max(laid / max(distance(lo.xyz, hi.xyz) + (lo.w + hi.w) * 1.2533141, 1e-3), 1.0);
    let eye = frame.camera.xyz;
    return array<vec4<f32>, 3>(vec4<f32>(lo.xyz - eye, lo.w), vec4<f32>(hi.xyz - eye, hi.w), ends * over);
}

// A card a cloud: a body's first ball draws its cloud, and a gas body's second its heavy gas.
@vertex
fn vs_fog(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> FogOut {
    var out: FogOut;
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    out.room = 0u;
    out.picture = 0u;
    out.sunned = 0.0;
    let m = particles[i].material;
    let first = m & 0x7FFFu;
    let part = i - first;
    // Its own kind: only the fragment stage is given `PUFF_ONLY`.
    let kind = (m >> 23u) & PUFF_KINDS;
    if (part > select(0u, 1u, kind == PUFF_GAS)) {
        return out;
    }
    let count = puff_count(first, (m >> 15u) & 0xFFu);
    let body = puff_body_of(first);
    let foot = puff_body(first);
    let indoor = particles[first].cell != 0u;
    gas_sinks = body.w > 0.5;
    var ball = vec4<f32>(0.0);
    out.ends = vec4<f32>(0.0);
    if (fog_stands(kind)) {
        var c = fog_halves(first, count, kind);
        if (kind == PUFF_WISP) {
            c = fog_column(first, count, kind);
        }
        if (c[0].w <= 0.0) {
            return out;
        }
        out.middle = c[0];
        out.shape = c[1];
        out.ends = c[2];
        let mid = (c[0].xyz + c[1].xyz) * 0.5;
        ball = vec4<f32>(mid + frame.camera.xyz,
                         distance(c[0].xyz, c[1].xyz) * 0.5 + max(c[0].w, c[1].w) * FOG_REACH);
    } else {
        let f = fog_of(first, count, kind, select(FOG_ALL, select(FOG_REST, FOG_HEAVY, part == 1u), kind == PUFF_GAS),
                       0.0);
        if (f[1].y <= 0.0) {
            return out;
        }
        out.middle = vec4<f32>(foot + f[0].xyz - frame.camera.xyz, f[0].w);
        out.shape = vec4<f32>(f[1].xyz, max(particles[first].m2.x, 1.0));
        ball = vec4<f32>(foot + f[0].xyz, max(f[0].w, f[1].x) * FOG_REACH);
    }
    var lamps = vec3<f32>(0.0);
    if (kind != PUFF_HAZE && puff_lamp_points(kind) > 0u) {
        lamps = puff_lamp_light(puff_lamp_at(foot, body, kind, 0u), frame.params.zw * 0.5, indoor);
    }
    out.lamp = vec4<f32>(lamps, body.w);
    out.picture = puff_seed(first);
    out.foot = vec4<f32>(foot, body.x);
    out.room = select(0u, 1u, indoor);
    // The sun's shadow once a body, at its middle.
    out.sunned = 0.0;
    if (!indoor) {
        out.sunned = 1.0;
        if (has(F_SHADOWS)) {
            out.sunned = sun_shadow(ball.xyz, frame.sun_dir.xyz, max(view_depth_at(ball.xyz), 0.1), frame.params.zw * 0.5);
        }
    }
    var lo = vec2<f32>(1e9);
    var hi = vec2<f32>(-1e9);
    if (!puff_outline(ball, &lo, &hi)) {
        lo = vec2<f32>(-1.0);
        hi = vec2<f32>(1.0);
    }
    lo = max(lo, vec2<f32>(-1.0));
    hi = min(hi, vec2<f32>(1.0));
    if (hi.x > lo.x && hi.y > lo.y) {
        out.clip = vec4<f32>(mix(lo, hi, vec2<f32>(vec2<u32>((0x32u >> vi) & 1u, (0x2Cu >> vi) & 1u))), 0.5, 1.0);
    }
    return out;
}

// The noise at `q` drawn out about its middle by `deep`, 0 to 1.
fn fog_noise(q: vec3<f32>, deep: f32) -> f32 {
    return clamp((vapour_noise_at(q).x - 0.5) * deep + 0.5, 0.0, 1.0);
}

// The sun's (`sunned` of it) and the sky's (a room's own) light on a cloud `over` thick overhead,
// seen along `dir`.
fn fog_daylight(over: f32, dir: vec3<f32>, indoor: bool, sunned: f32) -> vec3<f32> {
    let skylit = mix(0.2, 1.0, exp(-over * 0.6));
    if (indoor) {
        return frame.indoor_light.rgb * skylit;
    }
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(max(frame.sun.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        sky = pow(clamp(frame.ambient.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    sun = mix(vec3<f32>(luma(sun)), sun, 0.3) * smoothstep(-0.05, 0.05, frame.sun_dir.z) * sunned;
    let mu = dot(dir, frame.sun_dir.xyz);
    let g1 = 1.0 + 0.3025 - 1.1 * mu;
    let g2 = 1.0 + 0.0625 + 0.5 * mu;
    let phase = mix(0.6975 / (g1 * sqrt(g1)), 0.9375 / (g2 * sqrt(g2)), 0.35);
    let sunlit = exp(-over) * phase + 0.6 * exp(-over * 0.25) * mix(1.0, phase, 0.5) + 0.3 * exp(-over * 0.08);
    return sun * sunlit + sky * skylit;
}

// A column along the view `dir`: how thick it is there (x), how far up it the view passes (y, 0
// to 1), its strength there (z) and how far along the view (w).
fn fog_stood(in: FogOut, dir: vec3<f32>, wall: f32) -> vec4<f32> {
    let a = in.middle.xyz;
    let span = in.shape.xyz - a;
    let tall = max(length(span), 0.05);
    let axis = select(vec3<f32>(0.0, 0.0, 1.0), span / tall, tall > 0.05);
    // Where the view passes nearest the column's axis.
    let b = dot(dir, axis);
    let d = -dot(dir, a);
    let e = -dot(axis, a);
    let cross2 = max(1.0 - b * b, 0.08);
    let t = clamp((b * e - d) / cross2, 0.02, max(wall, 0.02));
    let p = dir * t;
    let u = dot(p - a, axis) / tall;
    let h = clamp(u, 0.0, 1.0);
    let spread = mix(in.middle.w, in.shape.w, h) * select(FOG_FUME_WIDE, FOG_WISP_WIDE, PUFF_ONLY == PUFF_WISP);
    let off = p - a - axis * (h * tall);
    let near = exp(-0.5 * dot(off, off) / (spread * spread));
    return vec4<f32>(mix(in.ends.x, in.ends.y, h) * near * spread * 2.5066283 * inverseSqrt(cross2), h,
                     mix(in.ends.z, in.ends.w, h) * near, t);
}

// A vent's threads at `at` from its foot, `h` up its column of `spread`: where two of the noise's
// ridges cross, long along the rise, swaying more with height, whole at the vent and broken above,
// two sheets of them one behind the other.
fn fog_threads(at: vec3<f32>, dir: vec3<f32>, h: f32, spread: f32) -> f32 {
    let time = frame.wind.w;
    var threads = 0.0;
    for (var sheet = 0; sheet < 2; sheet++) {
        let x = at + dir * (f32(sheet) - 0.5) * spread * FOG_WISP_SHEETS;
        let z = x.z - time * WISP_RISE;
        let sway = vapour_noise_at(vec3<f32>(x.xy * 0.7, z * WISP_CURL)) - 0.5;
        let xy = x.xy + sway * mix(WISP_SWAY.x, WISP_SWAY.y, h);
        let n = vapour_noise_at(vec3<f32>(xy * WISP_CELLS, z * WISP_CELLS * WISP_STRETCH));
        let r = clamp(vec2<f32>(1.0) - abs(n - 0.5) * 2.0 * FOG_WISP_RIDGE, vec2<f32>(0.0), vec2<f32>(1.0));
        let ridge = r.x * r.y;
        let whole = smoothstep(mix(0.2, 0.45, h), mix(0.4, 0.65, h), sway.y + 0.5);
        threads += ridge * ridge * ridge * whole;
    }
    // Even at the vent's mouth, where the march's many threads run together.
    return mix(FOG_WISP_MOUTH, threads * 0.5, smoothstep(0.0, 0.3, h)) * WISP_BOOST;
}

@fragment
fn fs_fog(in: FogOut) -> PuffDrawn {
    let kind = PUFF_ONLY;
    let px = in.clip.xy;
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let far = frame.inv_view_proj * vec4<f32>(ndc, 0.5, 1.0);
    let eye = frame.camera.xyz;
    let dir = normalize(far.xyz / far.w - eye);
    let wall = ice_room(px, 0.0);
    let indoor = in.room != 0u;
    let pre = pre_exposure();
    gas_sinks = kind == PUFF_GAS && in.lamp.w > 0.5;
    let tint = steam_tint(kind, in.picture);
    var tau = 0.0;
    var lit = vec3<f32>(0.0);
    var hides = 1.0;
    var at = eye;
    if (kind == PUFF_WISP) {
        let c = fog_stood(in, dir, wall);
        at = eye + dir * c.w;
        tau = c.x * fog_threads(at - in.foot.xyz, dir, c.y, mix(in.middle.w, in.shape.w, c.y) * FOG_WISP_WIDE)
            * FOG_WISP;
        let hue = tint.rgb / max(max(tint.r, max(tint.g, tint.b)), 1e-4);
        let sat = max(1.0 - min(hue.r, min(hue.g, hue.b)), 1e-4);
        let deep = vec3<f32>(1.0) - (vec3<f32>(1.0) - hue) * max(WISP_SATURATION / sat, 1.0);
        let pink = mix(max(deep, vec3<f32>(0.0)), vec3<f32>(1.0), WISP_WHITE);
        lit = fog_daylight(0.0, dir, indoor, in.sunned) * pink * WISP_ALBEDO * STEAM_ALBEDO + pink * (tint.w / pre);
        hides = WISP_HIDES;
    } else if (kind == PUFF_FUME) {
        // Self-lit as retail draws it, warmest over its grate.
        let c = fog_stood(in, dir, wall);
        at = eye + dir * c.w;
        let x = at - in.foot.xyz;
        let time = frame.wind.w;
        var q = (x - vec3<f32>(frame.wind.xy * 0.25, FUME_RISE) * time) / in.foot.w * FUME_CELLS * STEAM_CELLS;
        q.z -= time * STEAM_CHURN;
        let n = (fog_noise(q, VAPOUR_SWING.x) + fog_noise(q + dir * 0.5 + 1.9, VAPOUR_SWING.x)) * 0.5;
        let left = 1.0 - (1.0 - n) * FUME_EROSION / max(c.z * FOG_FUME_LUMPS, 1e-4);
        tau = c.x * 0.5 * (left + sqrt(left * left + VAPOUR_KEPT * VAPOUR_KEPT)) * mix(FUME_BILLOW.x, FUME_BILLOW.y, n)
            * FOG_FUME;
        let hue = tint.rgb / max(max(tint.r, max(tint.g, tint.b)), 1e-4);
        let world = (fog_daylight(0.0, dir, indoor, in.sunned) + in.lamp.rgb) * hue * FUME_ALBEDO;
        let low = exp(-max(x.z, 0.0) / FUME_GLOW_HEIGHT);
        lit = max(world, tint.rgb / pre) + mix(vec3<f32>(luma(hue)), hue, FUME_GLOW_HUE) * (tint.w / pre) * low;
    } else {
        // A Gaussian squashed along the height, crossed up to what is behind it.
        let squash = vec3<f32>(1.0, 1.0, in.middle.w / in.shape.x) / in.middle.w;
        let oo = -in.middle.xyz * squash;
        let dd = dir * squash;
        let a = dot(dd, dd);
        let b = dot(oo, dd) / a;
        let spread = inverseSqrt(a);
        let out2 = max(dot(oo, oo) - b * b * a, 0.0);
        let u0 = b / spread;
        let u1 = (wall + b) / spread;
        let share = 0.5 * (puff_erf(u1 * 0.70710678) - puff_erf(u0 * 0.70710678));
        let peak = exp(-0.5 * out2);
        tau = in.shape.y * peak * spread * 2.5066283 * share;
        if (tau < 1e-4) {
            discard;
        }
        // Its middle as seen: the mean of the share of its curve in front of the wall.
        let mean = spread * 0.39894228 * (exp(-0.5 * u0 * u0) - exp(-0.5 * u1 * u1)) / max(share, 1e-4);
        let t = clamp(-b + mean, 0.02, wall);
        at = eye + dir * t;
        let along = (t + b) / spread;
        let rho = in.shape.z * peak * exp(-0.5 * along * along);
        // How thick it is overhead from there.
        let r = dir * t - in.middle.xyz;
        let over = in.shape.y * exp(-0.5 * dot(r.xy, r.xy) / (in.middle.w * in.middle.w)) * in.shape.x * 1.2533141
            * (1.0 - puff_erf(r.z / (in.shape.x * 1.4142136))) * STEAM_SHADE_SHARE;
        let time = frame.wind.w;
        let x = at - in.foot.xyz;
        let rim = out2 / (FOG_REACH * FOG_REACH);
        let from_rim = FOG_RIM * FOG_RIM / (FOG_REACH * FOG_REACH);
        var n = 0.5;
        if (kind == PUFF_HAZE) {
            // Its churn alone, two looks along the view: lit by nothing but itself.
            let q = (x - vec3<f32>(frame.wind.xy * 0.1, 0.0) * time) / in.foot.w * STEAM_CELLS
                + vec3<f32>(0.0, 0.0, -time * STEAM_CHURN);
            n = (fog_noise(q, 2.2) + fog_noise(q + dir * 0.9 + 2.7, 2.2)) * 0.5;
            tau *= mix(0.4, 1.4, n) * FOG_HAZE;
            lit = tint.rgb * glow_of(vec3<f32>(1.0), tint.w);
            hides = HAZE_HIDES;
        } else {
            let sinks = in.lamp.w > 0.5;
            var q = (x - vec3<f32>(frame.wind.xy * 0.25, select(GAS_RISE, -GAS_SINK, sinks)) * time) / in.foot.w
                * STEAM_CELLS;
            q.z -= time * select(STEAM_CHURN, -STEAM_CHURN, sinks);
            n = fog_noise(q, VAPOUR_SWING.y);
            let m = fog_noise(q + dir * 0.7, VAPOUR_SWING.y);
            let up = (min(rho * VAPOUR_MEAN, 1.0) - 0.6) * 0.5;
            let billow = smoothstep(GAS_BILLOW.x - VAPOUR_GAS.x, GAS_BILLOW.y + VAPOUR_GAS.x, n + up)
                + smoothstep(GAS_BILLOW.x - VAPOUR_GAS.x, GAS_BILLOW.y + VAPOUR_GAS.x, m + up);
            tau *= billow * FOG_GAS;
            n = (n + m) * 0.5;
            let lamp = in.lamp.rgb * mix(0.2, 1.0, exp(-over * GAS_SHADE));
            lit = (fog_daylight(over, dir, indoor, in.sunned) * mix(0.8, 1.1, n) + lamp) * tint.rgb * STEAM_ALBEDO;
        }
        // Thinned to nothing at its reach, its rim ragged where the noise is thin.
        tau *= (1.0 - smoothstep(from_rim, 1.0, rim + (0.5 - n) * 0.35)) * in.shape.w;
    }
    let cover = 1.0 - exp(-tau);
    if (cover < 0.002) {
        discard;
    }
    var light = lit * cover * pre;
    let shows = 1.0 - cover * hides;
    if (frame.umbrae[0].w > 0.0) {
        light *= umbra(at);
    }
    if (!indoor) {
        if (has(F_ATMOSPHERE)) {
            let air = aerial(vec3<f32>(0.0), at, dir);
            light = light * (aerial(vec3<f32>(1.0), at, dir) - air) + air * pre * (1.0 - shows);
        } else {
            let fog = fog_amount(distance(at.xy, eye.xy));
            light = light * (1.0 - fog) + sky_colour(dir) * pre * fog * (1.0 - shows);
        }
    }
    var drawn: PuffDrawn;
    drawn.colour = vec4<f32>(min(light, vec3<f32>(HDR_MOST)), shows);
    drawn.reactive = vec4<f32>(clamp((1.0 - shows) * PUFF_REACTIVE, 0.0, 1.0));
    return drawn;
}
