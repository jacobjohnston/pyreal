// Lobes: a body of snow drawn light (`lobes.rs`), a prototype behind `light` in diagnose.txt.
//
// Its balls are gathered once a body, at its card's corners, into a few soft lobes up its height
// (`vs_lobes`), with the sun's shadow and the lamps found there too. A pixel crosses the lobes in
// closed form up to what is behind it, swollen into billows by one look into the baked noise,
// wears the sum by four more where the eye sees it, and shades it by how thick the lobes are from
// there toward the sun and overhead (`fs_lobes`): no march, no loop over its balls, no shadow
// lookup a pixel.

// How many lobes a body is gathered into, and how far up and down from its middle the outer two
// stand, in its balls' spreads of height.
const LOBES: u32 = 3u;
const LOBES_BAND: f32 = 1.2;
// How thick a ball is through its heart beside the march's, and how strong a view through it
// counts for the noise's wear a unit of its thickness.
const LOBES_THICK: f32 = 0.7;
const LOBES_STRONG: f32 = 0.3;
// How deep a view through it counts for its ice, a unit of its thickness.
const LOBES_ICE: f32 = 0.2;
// How much of the body's thickness shades it from the sun and from overhead (`vapour_shade`).
const LOBES_SHADE: f32 = 0.6;
// The deepest shade it takes: light scattered round inside it keeps its heart lit.
const LOBES_DEEPEST: f32 = 1.2;
// How much the fine grain moves the noise, and how much narrower a lobe is than its balls spread:
// balls gathered into one lobe would stand wider than they do.
const LOBES_GRAIN: f32 = 1.1;
// How thick it is in front of where the eye sees it.
const LOBES_SEEN: f32 = 0.7;
// How much of a thin view through it the noise wears away.
const LOBES_WEAR: f32 = 1.3;
const LOBES_NARROW: f32 = 1.05;
// Its billows: how many of the lumps' cells one is across, and how much narrower and wider they
// make a lobe where the view passes its body's middle.
const LOBES_BILLOW_CELLS: f32 = 2.6;
const LOBES_BILLOW: vec2<f32> = vec2<f32>(0.72, 1.22);
// How much the finest grain moves the noise.
const LOBES_FINE: f32 = 0.5;

struct LobesOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) first: u32,
    // The body's own (`puff_body_of`).
    @location(2) @interpolate(flat) body: vec4<f32>,
    // Each lobe's middle from the body's foot, and its spread across.
    @location(3) @interpolate(flat) lobe0: vec4<f32>,
    @location(4) @interpolate(flat) lobe1: vec4<f32>,
    @location(5) @interpolate(flat) lobe2: vec4<f32>,
    // Each lobe's spread up (x, y, z), and how much of the sun reaches the body (w).
    @location(6) @interpolate(flat) tall: vec4<f32>,
    // How thick each lobe is a metre at its middle.
    @location(7) @interpolate(flat) dense: vec4<f32>,
    @location(8) @interpolate(flat) lamp0: vec4<f32>,
    @location(9) @interpolate(flat) lamp1: vec4<f32>,
    @location(10) @interpolate(flat) lamp2: vec4<f32>,
}

// A card a body, by its first ball `i`.
@vertex
fn vs_lobes(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> LobesOut {
    var out: LobesOut;
    out.first = i;
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    let count = puff_count(i, (particles[i].material >> 15u) & 0xFFu);
    let foot = puff_body(i);
    // The balls' weight and their height's spread.
    var mass = 0.0;
    var mid = vec3<f32>(0.0);
    var zz = 0.0;
    for (var k = 0u; k < count; k++) {
        let b = puff_ball(i + k);
        let w = puff_weight(i + k);
        if (b.w <= 0.0 || w <= 0.0) {
            continue;
        }
        let s = b.w * PUFF_SPREAD;
        let m = w * s * s;
        let r = b.xyz - foot;
        mass += m;
        mid += m * r;
        zz += m * r.z * r.z;
    }
    if (mass <= 1e-6) {
        return out;
    }
    mid /= mass;
    let band = max(sqrt(max(zz / mass - mid.z * mid.z, 0.0)) * LOBES_BAND, 0.05);
    var ms = array<f32, LOBES>(0.0, 0.0, 0.0);
    var cs = array<vec3<f32>, LOBES>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    var across = array<f32, LOBES>(0.0, 0.0, 0.0);
    var up = array<f32, LOBES>(0.0, 0.0, 0.0);
    for (var k = 0u; k < count; k++) {
        let b = puff_ball(i + k);
        let w = puff_weight(i + k);
        if (b.w <= 0.0 || w <= 0.0) {
            continue;
        }
        let s = b.w * PUFF_SPREAD;
        let m = w * s * s;
        let r = b.xyz - foot;
        // Each ball shared between the lobes below and above it, so none jumps as it moves.
        let u = clamp((r.z - mid.z) / band, -1.0, 1.0);
        let share = array<f32, LOBES>(max(-u, 0.0), 1.0 - abs(u), max(u, 0.0));
        for (var l = 0u; l < LOBES; l++) {
            let ml = m * share[l];
            ms[l] += ml;
            cs[l] += ml * r;
            across[l] += ml * (dot(r.xy, r.xy) + 2.0 * s * s);
            up[l] += ml * (r.z * r.z + s * s);
        }
    }
    var lobes = array<vec4<f32>, LOBES>(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
    var tall = vec3<f32>(1.0);
    var dense = vec3<f32>(0.0);
    let thick = puff_thickness(PUFF_SNOW) * LOBES_THICK;
    for (var l = 0u; l < LOBES; l++) {
        if (ms[l] <= 1e-6) {
            continue;
        }
        let c = cs[l] / ms[l];
        let sxy = sqrt(max((across[l] / ms[l] - dot(c.xy, c.xy)) * 0.5, 1e-4)) * LOBES_NARROW;
        let sz = sqrt(max(up[l] / ms[l] - c.z * c.z, 1e-4)) * LOBES_NARROW;
        lobes[l] = vec4<f32>(c, sxy);
        tall[l] = sz;
        // As thick in all as its balls: each `thick` through its heart.
        dense[l] = thick * ms[l] / (2.5066283 * sxy * sxy * sz);
    }
    let b = puff_bounds(i);
    if (b.z <= b.x || b.w <= b.y) {
        return out;
    }
    let body = puff_body_of(i);
    let lamps = puff_lamps_once(i, body);
    // The sun's shadow once, at the body's middle.
    var sun = 0.0;
    if (particles[i].cell == 0u) {
        sun = 1.0;
        if (has(F_SHADOWS)) {
            let here = foot + mid;
            sun = sun_shadow(here, frame.sun_dir.xyz, max(view_depth_at(here), 0.1), vec2<f32>(0.0));
        }
    }
    let corners = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    out.clip = vec4<f32>(mix(b.xy, b.zw, corners[vi]), 0.5, 1.0);
    let h = frame.inv_view_proj * out.clip;
    out.world = h.xyz / h.w;
    out.body = body;
    out.lobe0 = lobes[0];
    out.lobe1 = lobes[1];
    out.lobe2 = lobes[2];
    out.tall = vec4<f32>(tall, sun);
    out.dense = vec4<f32>(dense, 0.0);
    out.lamp0 = lamps[0];
    out.lamp1 = lamps[1];
    out.lamp2 = lamps[2];
    return out;
}

// How thick a lobe (its middle `c`, spreads `s` across and `sz` up, `dense` a metre at its
// middle) is from `start` along `dir` as far as `most`: its thickness (x), where its share of it
// lies (y) and its spread along the way (z).
fn lobes_through(c: vec3<f32>, s: f32, sz: f32, dense: f32, start: vec3<f32>, dir: vec3<f32>, most: f32) -> vec3<f32> {
    let squash = vec3<f32>(1.0 / s, 1.0 / s, 1.0 / sz);
    let oo = (start - c) * squash;
    let dd = dir * squash;
    let a = dot(dd, dd);
    let b = dot(oo, dd) / a;
    let spread = inverseSqrt(a);
    let peak = exp(-0.5 * max(dot(oo, oo) - b * b * a, 0.0));
    let u0 = b / spread;
    let u1 = (most + b) / spread;
    let share = 0.5 * (puff_erf(u1 * 0.70710678) - puff_erf(u0 * 0.70710678));
    let mean = spread * 0.39894228 * (exp(-0.5 * u0 * u0) - exp(-0.5 * u1 * u1)) / max(share, 1e-4);
    return vec3<f32>(dense * peak * spread * 2.5066283 * share, clamp(-b + mean, 0.0, most), spread);
}

// Where the noise is read for `x`: whirling round the body at `foot` and sinking (`snow_shape`).
fn lobes_cells(x: vec3<f32>, foot: vec3<f32>, scale: f32) -> vec3<f32> {
    let time = frame.wind.w;
    let p = (x - foot) / scale;
    let cs = smokes_cs(time * SNOW_WHIRL);
    return vec3<f32>((cs.x * p.x - cs.y * p.y) * SNOW_CELLS.x, (cs.y * p.x + cs.x * p.y) * SNOW_CELLS.x,
                     (p.z + time * SNOW_SINK) * SNOW_CELLS.y);
}

@fragment
fn fs_lobes(in: LobesOut) -> PuffDrawn {
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let px = in.clip.xy;
    let wall = ice_room(px, 0.0);
    let foot = puff_body(in.first);
    let lobes = array<vec4<f32>, LOBES>(in.lobe0, in.lobe1, in.lobe2);
    // Billows: the lobes wider and narrower by the noise where the view passes the body's middle.
    let past = eye + dir * clamp(dot(foot + lobes[1].xyz - eye, dir), 0.0, wall);
    let billow = vapour_noise_at(lobes_cells(past, foot, in.body.x) * LOBES_BILLOW_CELLS + 9.7).x;
    let swell = mix(LOBES_BILLOW.x, LOBES_BILLOW.y, clamp((billow - 0.5) * 2.4 + 0.5, 0.0, 1.0));
    var total = 0.0;
    var seen = 0.0;
    var wide = 0.0;
    var crossed: array<vec3<f32>, LOBES>;
    for (var l = 0u; l < LOBES; l++) {
        crossed[l] = vec3<f32>(0.0);
        if (in.dense[l] <= 0.0) {
            continue;
        }
        crossed[l] = lobes_through(foot + lobes[l].xyz, lobes[l].w * swell, in.tall[l] * swell, in.dense[l], eye, dir,
                                   wall);
        total += crossed[l].x;
        seen += crossed[l].x * crossed[l].y;
    }
    if (total < 1e-3) {
        discard;
    }
    seen /= total;
    for (var l = 0u; l < LOBES; l++) {
        let off = crossed[l].y - seen;
        wide += crossed[l].x * (crossed[l].z * crossed[l].z + off * off);
    }
    // Where the eye sees it: as deep in as hides what is behind, its middle where it is thin.
    let part = clamp(LOBES_SEEN / total, 0.02, 0.5);
    let x = eye + dir * clamp(seen + sqrt(wide / total) * 0.6266 * log(part / (1.0 - part)), 0.02, wall);
    // Lumps, a grain and a finer one, and the lumps a little toward the sun for its folds.
    let q = lobes_cells(x, foot, in.body.x);
    let grain = vapour_noise_at(q * 5.3 + 5.1).y;
    let fine = vapour_noise_at(q * 14.0 + 2.3).x;
    let lump = (vapour_noise_at(q).x - 0.5) * 2.6 + 0.5;
    let n = clamp(lump + (grain - 0.5) * LOBES_GRAIN + (fine - 0.5) * LOBES_FINE, 0.0, 1.0);
    let ahead = clamp((vapour_noise_at(q + frame.sun_dir.xyz * STEAM_LOBE * 2.0).x - 0.5) * 2.6 + 0.5, 0.0, 1.0);
    let rho = total * LOBES_STRONG;
    let fold = clamp(1.0 + (clamp(lump, 0.0, 1.0) - ahead) * STEAM_FOLD * min(rho, 1.5), 0.5, 1.5);
    // Worn most where it is thin, with no hard cut: one look stands for the march's many.
    let keep = rho / (rho + (1.0 - n) * LOBES_WEAR) * mix(0.5, 1.5, n * n);
    let tau = total * keep;
    let through = exp(-tau);
    // How thick the body is from there toward the sun and overhead.
    let l = frame.sun_dir.xyz;
    var to_sun = 0.0;
    var to_sky = 0.0;
    for (var k = 0u; k < LOBES; k++) {
        if (in.dense[k] <= 0.0) {
            continue;
        }
        let c = foot + lobes[k].xyz;
        to_sun += lobes_through(c, lobes[k].w * swell, in.tall[k] * swell, in.dense[k], x, l, 1e4).x;
        to_sky += lobes_through(c, lobes[k].w * swell, in.tall[k] * swell, in.dense[k], x, vec3<f32>(0.0, 0.0, 1.0),
                                1e4).x;
    }
    let sun_depth = min(to_sun * LOBES_SHADE * STEAM_SHADE_SHARE, LOBES_DEEPEST);
    let over_depth = min(to_sky * LOBES_SHADE * STEAM_SHADE_SHARE, LOBES_DEEPEST);
    let indoor = particles[in.first].cell != 0u;
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    if (indoor) {
        sky = frame.indoor_light.rgb;
    }
    sun *= in.tall.w * smoothstep(-0.05, 0.05, l.z);
    sun = mix(vec3<f32>(luma(sun)), sun, 0.3);
    // The lamps at a few heights over the body, by nearness.
    var lamps = vec3<f32>(0.0);
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        let held = array<vec4<f32>, STEAM_LAMP_POINTS>(in.lamp0, in.lamp1, in.lamp2);
        var near = 1e-4;
        for (var k = 0u; k < STEAM_LAMP_POINTS; k++) {
            let b = puff_lamp_at(foot, in.body, PUFF_SNOW, k);
            let w = exp(-dot(x - b.xyz, x - b.xyz) / max(b.w * b.w, 1e-4)) + 1e-3;
            lamps += held[k].xyz * w;
            near += w;
        }
        lamps /= near;
    }
    let mu = dot(dir, l);
    let g1 = 1.0 + 0.3025 - 1.1 * mu;
    let g2 = 1.0 + 0.0625 + 0.5 * mu;
    let phase = mix(0.6975 / (g1 * sqrt(g1)), 0.9375 / (g2 * sqrt(g2)), 0.35);
    let sunlit = (exp(-sun_depth) * phase + 0.6 * exp(-sun_depth * 0.25) * mix(1.0, phase, 0.5)) * fold
        + 0.3 * exp(-sun_depth * 0.08);
    let skylit = mix(0.2, 1.0, exp(-over_depth * 0.6)) * mix(1.0, fold, 0.5);
    let lamp = lamps * mix(0.4, 1.0, exp(-over_depth * 0.3));
    // Rime where it is thin, ice where it is deep.
    let ice = mix(SNOW_RIME, SNOW_ICE, smoothstep(0.7, SNOW_DEEP, (total + tau) * 0.5 * LOBES_ICE + sun_depth * 0.25));
    var lit = (sun * sunlit + sky * skylit + lamp) * ice * STEAM_ALBEDO
        + SNOW_RIME * glow_of(vec3<f32>(1.0), SNOW_GLOW) * skylit * 1.5;
    lit *= (1.0 - through) * pre_exposure();
    if (frame.umbrae[0].w > 0.0) {
        lit *= umbra(x);
    }
    if (!indoor) {
        if (has(F_ATMOSPHERE)) {
            let air = aerial(vec3<f32>(0.0), x, dir);
            lit = lit * (aerial(vec3<f32>(1.0), x, dir) - air) + air * pre_exposure() * (1.0 - through);
        } else {
            let fog = fog_amount(distance(x.xy, eye.xy));
            lit = lit * (1.0 - fog) + sky_colour(dir) * pre_exposure() * fog * (1.0 - through);
        }
    }
    var out: PuffDrawn;
    out.colour = vec4<f32>(min(lit, vec3<f32>(HDR_MOST)), through);
    out.reactive = vec4<f32>(clamp((1.0 - through) * PUFF_REACTIVE, 0.0, 1.0));
    return out;
}
