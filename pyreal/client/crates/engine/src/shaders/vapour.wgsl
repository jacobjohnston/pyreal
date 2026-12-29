// Soft vapour summed, not marched (`vapour.rs`): every body of steam, frost mist, haze, gas, fume
// and smoke in one small pass.
//
// Each ball's light is found once a frame into a table, a column a ball (`fs_vapour_light`). A
// pixel then sums the balls its view crosses in closed form: a Gaussian's thickness along the view
// up to what is behind it, worn by one look into a baked noise at the ball's visible middle, and
// laid over one another by how far in front of each the others stand, so no ball is sorted and
// none pops (`fs_vapour`). `fs_vapour_laid` lays the small picture over the frame's.

// The balls' light (`VAPOUR_ROWS`), and the baked noise with the balls' map on its last rows.
@group(3) @binding(21) var vapour_light: texture_2d<f32>;
@group(3) @binding(22) var vapour_noise: texture_2d<f32>;

// The noise: cells a side before it repeats, texels a side, a tile's texels with its border, and
// tiles across (`vapour.rs`).
const VAPOUR_CELLS: f32 = 8.0;
const VAPOUR_SIDE: f32 = 96.0;
const VAPOUR_TILE: f32 = 98.0;
const VAPOUR_ACROSS: u32 = 12u;
const VAPOUR_NOISE_SIZE: vec2<f32> = vec2<f32>(1176.0, 787.0);
const VAPOUR_MAP: vec2<i32> = vec2<i32>(1024, 784);
// The most balls a pixel sums.
const VAPOUR_NEAR: u32 = 24u;
// A smoke ball's spread over its reach, and how opaque a crossed ball must be to count.
const VAPOUR_SMOKE_SPREAD: f32 = 0.42;
const VAPOUR_LEAST: f32 = 0.0015;
// How strong smoke is where it starts to thin away to its edge, and its own lumps' share of its
// shade.
const VAPOUR_SMOKE_THIN: f32 = 0.9;
const VAPOUR_SMOKE_LUMP: f32 = 1.0;
// How much thicker the grains the march finds in dust make it, and snow's fine lumps it.
const VAPOUR_DUST: f32 = 2.0;
const VAPOUR_SNOW: f32 = 2.0;
// The share of the lamps' light it takes where it is thin (deeper in, it shades them as it does the
// sky), half of it gray.
const VAPOUR_SMOKE_LAMPS: f32 = 0.5;
// How much nearer a whirl's own light its march looks than its balls' middles are.
const VAPOUR_WHIRL_LAMPS: f32 = 3.0;
// How gently it thins out at its edge (`SMOKES_EDGE` is the march's).
const VAPOUR_SMOKE_EDGE: f32 = 0.5;
// How strong a body is over all a view crosses, beside its strongest there (a bell curve's own mean).
const VAPOUR_MEAN: f32 = 0.71;
// How much of thin steam one look into the noise leaves, over its strength: the march's many looks
// never wear a neck through.
const VAPOUR_KEPT: f32 = 1.4;
// Where a soft ball's rim starts to fade (its distance squared, over its reach's), and how far the
// noise moves it.
const VAPOUR_RIM: f32 = 0.2;
const VAPOUR_RAGGED: f32 = 1.0;
// How far the noise swings in steam and in gas, less than the march's (2.2): a look or two stand
// for its many.
const VAPOUR_SWING: vec2<f32> = vec2<f32>(1.7, 1.4);
// Gas: how much wider its billows' edges are than the march's, and how thick it is beside it, so what
// is behind many balls still shows.
const VAPOUR_GAS: vec2<f32> = vec2<f32>(0.25, 0.65);
// The small picture's lines, about.
const VAPOUR_LINES: i32 = 540;
// One where dust is summed as its main look (`light_vapour.wgsl`): evener, less in its own shade.
override VAPOUR_DUST_MAIN: f32 = 0.0;

struct VapourOut {
    @builtin(position) clip: vec4<f32>,
    // The balls' columns, from and to, and the slot of the small picture.
    @location(0) @interpolate(flat) balls: vec3<u32>,
}

// Column `c`'s ball: its body's first particle (x), its own (y) and how many the body has (z).
fn vapour_of(c: u32) -> vec3<u32> {
    let m = textureLoad(vapour_noise, vec2<i32>(i32(c) % VAPOUR_MAP.x, VAPOUR_MAP.y + i32(c) / VAPOUR_MAP.x), 0);
    let first = u32(m.x) * 128u + u32(m.y);
    return vec3<u32>(first, first + u32(m.z), u32(m.w));
}

fn vapour_row(c: u32, row: i32) -> vec4<f32> {
    return textureLoad(vapour_light, vec2<i32>(i32(c), row), 0);
}

// The baked noise at `q` cells: two of three octaves each, 0 to 1.
fn vapour_noise_at(q: vec3<f32>) -> vec2<f32> {
    let t = fract(q / VAPOUR_CELLS) * VAPOUR_SIDE;
    let z = floor(t.z);
    let s = u32(z);
    let tile = vec2<f32>(f32(s % VAPOUR_ACROSS), f32(s / VAPOUR_ACROSS)) * VAPOUR_TILE;
    let v = textureSampleLevel(vapour_noise, samp_clamp, (tile + 1.0 + t.xy) / VAPOUR_NOISE_SIZE, 0.0);
    return mix(v.xz, v.yw, t.z - z);
}

fn vapour_kind(i: u32) -> u32 {
    return (particles[i].material >> 23u) & PUFF_KINDS;
}

// Whether a kind is a creature's smoke, dust or whirl (`smoke.wgsl`'s), the last two in a crowd's
// stead (`crowding.rs`).
fn vapour_smokes(kind: u32) -> bool {
    return kind >= PUFF_SMOKE && kind <= SMOKES_WHIRLING;
}

// A ball's shape: how far its middle is moved down (x), its spread across (y) and up (z), its
// reach (w).
fn vapour_shape_of(j: u32, kind: u32) -> vec4<f32> {
    if (vapour_smokes(kind)) {
        let b = smokes_ball(j);
        return vec4<f32>(0.0, b.w * VAPOUR_SMOKE_SPREAD, b.w * VAPOUR_SMOKE_SPREAD, b.w);
    }
    let b = puff_ball(j);
    let s = b.w * PUFF_SPREAD;
    if (kind == PUFF_GAS && gas_pools(j)) {
        let flat = mix(1.0, GAS_POOL_FLAT, puff_age(j));
        let wide = gas_wide(j);
        return vec4<f32>(2.0 * s * (1.0 - flat), s * wide, s * flat, b.w * wide);
    }
    return vec4<f32>(0.0, s, s, b.w * select(1.0, SNOW_CUT, kind == PUFF_SNOW));
}

// How thick ball `j` is a metre at its middle (x), and its strength (y).
fn vapour_thick(j: u32, kind: u32) -> vec2<f32> {
    if (vapour_smokes(kind)) {
        let w = SMOKES_STRENGTH * clamp(particles[j].alpha, 0.0, 1.0);
        return vec2<f32>(w / max(smokes_ball(j).w, 1e-3) * select(1.0, VAPOUR_DUST, kind == PUFF_DUST), w);
    }
    let w = puff_weight(j);
    let s = max(puff_ball(j).w * PUFF_SPREAD, 1e-4);
    var thick = w * puff_thickness(kind) * puff_share(j, kind) / (s * 2.5066283);
    if (kind == PUFF_GAS && gas_pools(j)) {
        let flat = mix(1.0, GAS_POOL_FLAT, puff_age(j));
        let wide = gas_wide(j);
        thick *= GAS_POOL_THICKNESS / (wide * wide * flat);
    }
    return vec2<f32>(thick * select(1.0, VAPOUR_SNOW, kind == PUFF_SNOW), w);
}

// How much of its body's strength at smoke ball `j`'s middle is the ball's own: one for a puff
// standing alone, little for one of a crowd.
fn vapour_alone(j: u32, first: u32, count: u32) -> f32 {
    let b = smokes_ball(j);
    var all = 1e-4;
    for (var k = 0u; k < count; k++) {
        let o = smokes_ball(first + k);
        let d = o.xyz - b.xyz;
        let s = max(o.w * VAPOUR_SMOKE_SPREAD, 1e-3);
        all += clamp(particles[first + k].alpha, 0.0, 1.0) * exp(-0.5 * dot(d, d) / (s * s));
    }
    return clamp(clamp(particles[j].alpha, 0.0, 1.0) / all, 0.0, 1.0);
}

@vertex
fn vs_vapour_light(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(vi & 1u) * 4.0 - 1.0, f32(vi >> 1u) * 4.0 - 1.0, 0.5, 1.0);
}

// A ball's column of the table:
//   0 the sun's light on it, and how thick its body is toward the sun
//   1 the sky's (or the room's), and how thick its body is overhead
//   2 the lamps', and how thick it is itself through half of it
//   3 its colour, and how much of it glows
//   4 its middle from the eye, and its reach
//   5 its spread across and up, how thick it is a metre at its middle, its strength
//   6 its body's middle from the eye, and reach round it
//   7 its body's noise's scale (smoke: its puffs' mean reach), whether it sinks, its kind, whether
//     it stands in a room
@fragment
fn fs_vapour_light(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let c = u32(at.x);
    let row = u32(at.y);
    let ball_of = vapour_of(c);
    let j = ball_of.y;
    let first = ball_of.x;
    let count = ball_of.z;
    let kind = vapour_kind(j);
    let p = particles[j];
    let indoor = p.cell != 0u;
    let smoke = vapour_smokes(kind);
    gas_sinks = false;
    if (kind == PUFF_GAS) {
        gas_sinks = puff_body_of(first).w > 0.5;
    }
    let shape = vapour_shape_of(j, kind);
    let thick = vapour_thick(j, kind);
    let here = vec3<f32>(p.m0.w, p.m1.w, p.m2.w - shape.x);
    if (row == 3u) {
        if (smoke) {
            let fk = smokes_kind(kind);
            let hue = pow(puff_tint(p.flags), vec3<f32>(fk.lift));
            let deep = max(mix(vec3<f32>(luma(hue)), hue, select(SMOKES_HUE, 1.0, fk.grit > 0.0)), vec3<f32>(0.0));
            // With dust's colour, how far its ball stands alone.
            return vec4<f32>(mix(vec3<f32>(SMOKES_DARKEST), vec3<f32>(1.0), deep) * fk.albedo,
                             select(0.0, vapour_alone(j, first, count), kind == PUFF_DUST));
        }
        return steam_tint(kind, puff_seed(first));
    }
    if (row == 4u) {
        return vec4<f32>(here - frame.camera.xyz, shape.w);
    }
    if (row == 5u) {
        let copies = select(max(particles[first].m2.x, 1.0), 1.0, smoke);
        return vec4<f32>(shape.y, shape.z, thick.x * copies, thick.y);
    }
    if (row == 6u) {
        var lo = vec3<f32>(1e9);
        var hi = vec3<f32>(-1e9);
        for (var k = 0u; k < count; k++) {
            let i = first + k;
            let s = vapour_shape_of(i, kind);
            let o = vec3<f32>(particles[i].m0.w, particles[i].m1.w, particles[i].m2.w - s.x) - frame.camera.xyz;
            lo = min(lo, o - s.w);
            hi = max(hi, o + s.w);
        }
        return vec4<f32>((lo + hi) * 0.5, length(hi - lo) * 0.5);
    }
    if (row == 7u) {
        if (smoke) {
            var size = 0.0;
            for (var k = 0u; k < count; k++) {
                size = max(size, particles[first + k].m2.y);
            }
            return vec4<f32>(size * SMOKES_REACH * SMOKES_SIZE, 0.0, f32(kind), select(0.0, 1.0, indoor));
        }
        return vec4<f32>(puff_body_of(first).x, select(0.0, 1.0, gas_sinks), f32(kind), select(0.0, 1.0, indoor));
    }
    // How thick the body's balls are from its middle toward the sun and overhead.
    if (row < 2u) {
        let l = select(vec3<f32>(0.0, 0.0, 1.0), frame.sun_dir.xyz, row == 0u);
        var depth = 0.0;
        if (kind != PUFF_HAZE && !(indoor && row == 0u)) {
            for (var k = 0u; k < count; k++) {
                let i = first + k;
                let s = vapour_shape_of(i, kind);
                let o = vec3<f32>(particles[i].m0.w, particles[i].m1.w, particles[i].m2.w - s.x) - here;
                let along = dot(o, l);
                depth += vapour_thick(i, kind).x * s.y * 1.2533141 * exp(-(dot(o, o) - along * along) / (2.0 * s.y * s.y))
                    * (1.0 + puff_erf(along / (s.y * 1.4142136)));
            }
        }
        if (row == 0u) {
            var sun = frame.sun_light.rgb;
            if (!has(F_PHYSICAL)) {
                sun = pow(frame.sun.rgb, vec3<f32>(2.2));
            }
            var vis = 0.0;
            if (!indoor) {
                vis = 1.0;
                if (has(F_SHADOWS)) {
                    vis = sun_shadow(here, frame.sun_dir.xyz, max(view_depth_at(here), 0.1), at.xy);
                }
            }
            sun *= vis * smoothstep(-0.05, 0.05, frame.sun_dir.z);
            if (!smoke) {
                sun = mix(vec3<f32>(luma(sun)), sun, 0.3);
            }
            return vec4<f32>(sun, depth);
        }
        var sky = frame.sky_light.rgb;
        if (!has(F_PHYSICAL)) {
            sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
        }
        if (smoke) {
            sky *= 0.8;
        }
        if (indoor) {
            sky = frame.indoor_light.rgb;
        } else if (kind == 1u) {
            sky = mix(vec3<f32>(luma(sky)), sky, STEAM_SKY_HUE);
        }
        if (smoke && has(F_GI)) {
            let b = probe_light(here, vec3<f32>(0.0, 0.0, 1.0), indoor);
            sky = mix(sky, select(b.rgb, sky * 0.5 + b.rgb, indoor), b.a);
        }
        return vec4<f32>(sky, depth);
    }
    // The lamps: smoke's at the ball, vapour's at the few heights over its body, by nearness.
    var lamps = vec3<f32>(0.0);
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        if (smoke) {
            let up = vec3<f32>(0.0, 0.0, 1.0);
            let on = puff_lamp_px(vec4<f32>(here, 1.0));
            lamps = lamps_held_open(lamp_light(here, up, up, 1.0, vec3<f32>(0.0),
                                               G_VOLUME_LIT | select(0u, G_INDOOR, indoor), max(view_depth_at(here), 0.1),
                                               select(frame.params.zw * 0.5, on, on.x >= 0.0), false).diffuse, indoor)
                * SMOKES_LAMPS;
            if (kind == PUFF_SMOKE) {
                lamps = mix(vec3<f32>(luma(lamps)), lamps, 0.5) * VAPOUR_SMOKE_LAMPS;
            } else if (kind == SMOKES_WHIRLING) {
                lamps *= VAPOUR_WHIRL_LAMPS;
            }
        } else {
            let body = puff_body_of(first);
            let foot = puff_body(first);
            var near = 1e-4;
            for (var k = 0u; k < puff_lamp_points(kind); k++) {
                let b = puff_lamp_at(foot, body, kind, k);
                let w = exp(-dot(here - b.xyz, here - b.xyz) / max(b.w * b.w, 1e-4)) + 1e-3;
                lamps += puff_lamp_light(b, frame.params.zw * 0.5, indoor) * w;
                near += w;
            }
            lamps /= near;
        }
    }
    return vec4<f32>(lamps, thick.x * shape.y);
}

// The rectangle round balls `v` (from in the low 12 bits, to in the next 12, slot above), the whole
// screen when the eye is in one.
@vertex
fn vs_vapour(@builtin(vertex_index) vi: u32, @builtin(instance_index) v: u32) -> VapourOut {
    let start_at = v & 0xFFFu;
    let end_at = (v >> 12u) & 0xFFFu;
    var lo = vec2<f32>(1e9);
    var hi = vec2<f32>(-1e9);
    for (var c = start_at; c < end_at; c++) {
        let ball_of = vapour_of(c);
        let s = vapour_shape_of(ball_of.y, vapour_kind(ball_of.y));
        if (s.w <= 0.0) {
            continue;
        }
        let p = particles[ball_of.y];
        if (!puff_outline(vec4<f32>(p.m0.w, p.m1.w, p.m2.w - s.x, s.w), &lo, &hi)) {
            lo = vec2<f32>(-1.0);
            hi = vec2<f32>(1.0);
            break;
        }
    }
    lo = max(lo, vec2<f32>(-1.0));
    hi = min(hi, vec2<f32>(1.0));
    var out: VapourOut;
    out.balls = vec3<u32>(start_at, end_at, v >> 24u);
    out.clip = vec4<f32>(mix(lo, hi, vec2<f32>(vec2<u32>((0x32u >> vi) & 1u, (0x2Cu >> vi) & 1u))), 0.5, 1.0);
    if (hi.x <= lo.x || hi.y <= lo.y) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

// The share of a bell curve before `x` (its spread one): a smooth stand-in for the exact one.
fn vapour_before(x: f32) -> f32 {
    return smoothstep(-2.2, 2.2, x);
}

// A whirl at `r` from its middle, as `smokes_at` winds it: where its noise is read, and how much
// denser its arms and its heart are there.
fn vapour_whirl(r: vec3<f32>, axis: vec3<f32>, size: f32, cells: f32) -> vec4<f32> {
    let along = dot(r, axis);
    let q = r - axis * along;
    let rr = length(q);
    let u = normalize(cross(axis, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 1e-4, 0.0));
    let turn = atan2(dot(q, cross(axis, u)), dot(q, u)) - SMOKES_WHIRL.x * rr / size + frame.wind.w * SMOKES_WHIRL.y;
    let ring = smokes_cs(turn) * SMOKES_WHIRL_RING;
    let out = rr / size;
    let arms = mix(1.0, mix(0.3, 1.0, 0.5 + 0.5 * cos(SMOKES_WHIRL_ARMS * turn)), smoothstep(0.1, 0.7, out));
    let thick = max(size * (0.5 + 0.6 * out), 0.05);
    return vec4<f32>(ring, (rr + frame.wind.w * SMOKES_WHIRL.z) * cells + along * cells * 0.5,
                     arms * (1.0 + SMOKES_WHIRL_HEART * exp(-out / 0.3)) * exp(-(along * along) / (thick * thick)));
}

// How the noise wears ball of `kind` at `x` where the balls round it are `rho` strong: the share kept
// (x), how its lobe there faces the sun (y) and the sky (z), and the noise there (w).
fn vapour_worn(x: vec3<f32>, most: f32, kind: u32, first: u32, body: vec4<f32>, dir: vec3<f32>) -> vec4<f32> {
    let indoor = body.w > 0.5;
    let time = frame.wind.w;
    let foot = puff_body(first);
    if (kind == SMOKES_WHIRLING) {
        let fk = smokes_kind(kind);
        let size = max(body.x, 0.1);
        let cells = min(fk.cells / size, SMOKES_FINEST);
        let p = particles[first];
        let axis = vec3<f32>(p.m1.y, p.m2.z, p.m2.x);
        let toward = select(frame.sun_dir.xyz, vec3<f32>(0.0, 0.0, 1.0), indoor);
        let here = vapour_whirl(x - foot, axis, size, cells);
        let ahead = vapour_whirl(x - foot + toward * size * SMOKES_LUMP * 0.5, axis, size, cells);
        let n = smoothstep(0.25, 0.75, vapour_noise_at(here.xyz).x);
        let base = 1.0 - exp(-most * 2.0);
        let erode = fk.erode * clamp(size / SMOKES_WISP, 0.35, 1.0);
        let dense = smoothstep(0.0, VAPOUR_SMOKE_EDGE, base - erode * (1.0 - n)) * here.w;
        let lump = smoothstep(0.0, SMOKES_EDGE,
                              base - erode * (1.0 - smoothstep(0.25, 0.75, vapour_noise_at(ahead.xyz).x))) * ahead.w;
        return vec4<f32>(dense, lump, lump * select(0.5, 1.0, indoor), n);
    }
    if (vapour_smokes(kind)) {
        let fk = smokes_kind(kind);
        let size = max(body.x, 0.05);
        let cells = min(fk.cells / size, SMOKES_FINEST);
        let r = x - foot;
        let turn = smokes_cs(time * fk.swirl);
        let spun = vec3<f32>(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x, r.z);
        let q = (spun - vec3<f32>(frame.wind.xy * time * 0.25, time * fk.rise / cells)) * cells;
        let warp = vapour_noise_at(q * 0.6 + 3.1) - 0.5;
        let w = vec3<f32>(warp, 0.0) * 1.4;
        // Dust's streaks and grains fill it more evenly than one look does.
        let dust = kind == PUFF_DUST;
        let main = select(0.0, VAPOUR_DUST_MAIN, dust);
        let n = mix(0.5, smoothstep(0.25, 0.75, vapour_noise_at(q + w).x), mix(1.0, LIGHT_DUST_EVEN, main));
        let toward = select(frame.sun_dir.xyz, vec3<f32>(0.0, 0.0, 1.0), indoor);
        let ahead = smoothstep(0.25, 0.75, vapour_noise_at(q + w + toward * size * SMOKES_LUMP * 0.5 * cells).x);
        let base = 1.0 - exp(-most * 2.0);
        let erode = fk.erode * clamp(size / SMOKES_WISP, 0.35, 1.0);
        let dense = smoothstep(0.0, VAPOUR_SMOKE_EDGE * select(1.0, mix(1.6, 2.6, main), dust),
                               base - erode * select(1.0, 0.75, dust) * (1.0 - n)) * mix(1.0, LIGHT_DUST_SUMMED, main);
        // A puff standing alone (the caller's `body.y`) keeps a thin haze where it is worn away.
        let haze = LIGHT_DUST_HAZE * smoothstep(0.05, 0.4, base)
            * smoothstep(LIGHT_DUST_LONE.x, LIGHT_DUST_LONE.y, select(0.0, body.y, dust));
        let lump = smoothstep(0.0, SMOKES_EDGE, base - erode * (1.0 - ahead)) * mix(1.0, LIGHT_LUMP, main);
        return vec4<f32>(max(dense, haze), lump, lump * select(0.5, 1.0, indoor), n);
    }
    let rho = most * select(1.0, VAPOUR_MEAN, kind == PUFF_GAS);
    var rise = select(STEAM_RISE, -FROST_SINK, kind == 2u);
    var churn = STEAM_CHURN;
    var cells = STEAM_CELLS;
    var erosion = STEAM_EROSION;
    if (kind == PUFF_FUME) {
        rise = FUME_RISE;
        cells = FUME_CELLS * STEAM_CELLS;
        erosion = FUME_EROSION;
    }
    if (kind == PUFF_GAS) {
        rise = select(GAS_RISE, -GAS_SINK, body.y > 0.5);
        churn = select(STEAM_CHURN, -STEAM_CHURN, body.y > 0.5);
    }
    if (kind == PUFF_HAZE) {
        let h = (x - foot - vec3<f32>(frame.wind.xy * 0.1, 0.0) * time) / body.x * STEAM_CELLS;
        let n = clamp((vapour_noise_at(h + vec3<f32>(0.0, 0.0, -time * STEAM_CHURN)).x - 0.5) * 2.2 + 0.5, 0.0, 1.0);
        return vec4<f32>(mix(0.4, 1.4, n), 1.0, 1.0, n);
    }
    if (kind == PUFF_SNOW) {
        // As `snow_shape`: whirling and sinking, its edge eaten hard.
        let p = (x - foot) / body.x;
        let cs = smokes_cs(time * SNOW_WHIRL);
        let h = vec3<f32>((cs.x * p.x - cs.y * p.y) * SNOW_CELLS.x, (cs.y * p.x + cs.x * p.y) * SNOW_CELLS.x,
                          (p.z + time * SNOW_SINK) * SNOW_CELLS.y);
        let n = clamp((vapour_noise_at(h).x - 0.5) * 2.6 + 0.5, 0.0, 1.0);
        let toward = clamp((vapour_noise_at(h + frame.sun_dir.xyz * STEAM_LOBE * 2.0).x - 0.5) * 2.6 + 0.5, 0.0, 1.0);
        let fold = clamp(1.0 + (n - toward) * STEAM_FOLD * min(rho, 1.5), 0.5, 1.5);
        return vec4<f32>(max(rho - (1.0 - n) * SNOW_EROSION * 0.5, 0.0) / max(rho, 1e-4) * mix(0.6, 1.5, n * n),
                         fold, mix(1.0, fold, 0.5), n);
    }
    var q = (x - foot - vec3<f32>(frame.wind.xy * 0.25, rise) * time) / body.x * cells;
    q.z -= time * churn;
    let deep = select(VAPOUR_SWING.x, VAPOUR_SWING.y, kind == PUFF_GAS);
    let n = clamp((vapour_noise_at(q).x - 0.5) * deep + 0.5, 0.0, 1.0);
    let billow = select(vec2<f32>(0.6, 1.4), FUME_BILLOW, kind == PUFF_FUME);
    if (kind == PUFF_GAS) {
        // Two looks along the view stand for the march's many: softer than one.
        let m = clamp((vapour_noise_at(q + dir * 0.7).x - 0.5) * deep + 0.5, 0.0, 1.0);
        let up = (min(rho, 1.0) - 0.6) * 0.5;
        let k = smoothstep(GAS_BILLOW.x - VAPOUR_GAS.x, GAS_BILLOW.y + VAPOUR_GAS.x, n + up)
            + smoothstep(GAS_BILLOW.x - VAPOUR_GAS.x, GAS_BILLOW.y + VAPOUR_GAS.x, m + up);
        return vec4<f32>(k * VAPOUR_GAS.y, 1.0, mix(0.8, 1.1, n), (n + m) * 0.5);
    }
    let left = 1.0 - (1.0 - n) * erosion / max(rho, 1e-4);
    let keep = 0.5 * (left + sqrt(left * left + VAPOUR_KEPT * VAPOUR_KEPT)) * mix(billow.x, billow.y, n);
    let toward = clamp((vapour_noise_at(q + frame.sun_dir.xyz * STEAM_LOBE).x - 0.5) * 2.2 + 0.5, 0.0, 1.0);
    let fold = clamp(1.0 + (n - toward) * STEAM_FOLD * min(rho, 1.5), 0.55, 1.4);
    return vec4<f32>(keep, fold, mix(1.0, fold, 0.5), n);
}

// How much of its body's thickness shades a ball: a crowd's bodies are balls laid over one another,
// of which the eye sees the lit front.
fn vapour_shade(kind: u32) -> f32 {
    switch kind {
        case PUFF_DUST: { return 0.2; }
        case SMOKES_WHIRLING: { return 0.05; }
        case PUFF_SNOW: { return 0.15; }
        default: { return 1.0; }
    }
}

// The light a ball sends toward the eye from its place `off` from its middle: its table column's,
// deeper in its own shade the further from the light, its lobes as `worn` (`vapour_worn`).
fn vapour_lit(c: u32, kind: u32, off: vec3<f32>, foot_up: f32, worn: vec4<f32>, spread: f32,
              dir: vec3<f32>) -> vec3<f32> {
    let tint = vapour_row(c, 3);
    if (kind == PUFF_HAZE) {
        return tint.rgb * glow_of(vec3<f32>(1.0), tint.w);
    }
    let sun = vapour_row(c, 0);
    let sky = vapour_row(c, 1);
    let lamp_row = vapour_row(c, 2);
    let lamps = lamp_row.rgb;
    let own = lamp_row.w;
    let pre = pre_exposure();
    let l = frame.sun_dir.xyz;
    let mu = dot(dir, l);
    // How much thicker or thinner it is toward the light than from its middle.
    let to_sun = max(sun.w - own * dot(off, l) / max(spread, 1e-3), 0.0) * vapour_shade(kind);
    let to_sky = max(sky.w - own * off.z / max(spread, 1e-3), 0.0) * vapour_shade(kind);
    if (vapour_smokes(kind)) {
        let fk = smokes_kind(kind);
        let far = fk.thick * SMOKES_FAR;
        let lump = VAPOUR_SMOKE_LUMP;
        let phase = mix(smokes_phase(mu, 0.7), smokes_phase(mu, -0.2), 1.0 - fk.forward);
        let ts = to_sun * far + worn.y * lump;
        let tu = to_sky * far + worn.z * lump;
        // Dust and whirls take the lamps whole, as the march gives them.
        let taken = select(1.0, smokes_through(tu), kind == PUFF_SMOKE);
        return tint.rgb * (sun.rgb * phase * smokes_through(ts) + sky.rgb * smokes_through(tu) + lamps * taken);
    }
    let sun_depth = to_sun * STEAM_SHADE_SHARE;
    let over_depth = to_sky * STEAM_SHADE_SHARE;
    let g1 = 1.0 + 0.3025 - 1.1 * mu;
    let g2 = 1.0 + 0.0625 + 0.5 * mu;
    let phase = mix(0.6975 / (g1 * sqrt(g1)), 0.9375 / (g2 * sqrt(g2)), 0.35);
    let sunlit = (exp(-sun_depth) * phase + 0.6 * exp(-sun_depth * 0.25) * mix(1.0, phase, 0.5)) * worn.y
        + 0.3 * exp(-sun_depth * 0.08);
    let skylit = mix(0.2, 1.0, exp(-over_depth * 0.6)) * worn.z;
    let lamp = lamps * select(mix(0.4, 1.0, exp(-over_depth * 0.3)), mix(0.2, 1.0, exp(-over_depth * GAS_SHADE)),
                              kind == PUFF_GAS);
    let falls = sun.rgb * sunlit + sky.rgb * skylit + lamp;
    if (kind == PUFF_FUME) {
        let hue = tint.rgb / max(max(tint.r, max(tint.g, tint.b)), 1e-4);
        let foot = exp(-max(foot_up, 0.0) / FUME_GLOW_HEIGHT);
        return max(falls * hue * FUME_ALBEDO, tint.rgb / pre)
            + mix(vec3<f32>(luma(hue)), hue, FUME_GLOW_HUE) * (tint.w / pre) * foot * worn.z;
    }
    if (kind == PUFF_SNOW) {
        // Rime where it is thin, ice where it is deep.
        let ice = mix(SNOW_RIME, SNOW_ICE, smoothstep(0.7, SNOW_DEEP, worn.x + sun_depth * 0.25));
        return falls * ice * STEAM_ALBEDO + tint.rgb * glow_of(vec3<f32>(1.0), tint.w) * skylit * 1.5;
    }
    return falls * tint.rgb * STEAM_ALBEDO + tint.rgb * glow_of(vec3<f32>(1.0), tint.w) * skylit * 1.5;
}

// Whether a kind's balls fray out at their rims: gas, haze and smoke, but not steam's thin necks.
fn vapour_frays(kind: u32) -> bool {
    return kind == PUFF_GAS || kind == PUFF_HAZE || vapour_smokes(kind);
}

// Where a kind's balls start to fade toward their rims: dust as its main look holds further out.
fn vapour_rim(kind: u32) -> f32 {
    return select(0.55, mix(VAPOUR_RIM, 0.55, select(0.0, VAPOUR_DUST_MAIN, kind == PUFF_DUST)), vapour_frays(kind));
}

// The balls `from`..`to` along pixel `px`'s view: their light, pre-exposed and premultiplied, and how
// much of what is behind them shows.
fn vapour_seen(px: vec2<f32>, start_at: u32, end_at: u32) -> vec4<f32> {
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, 0.5, 1.0);
    let eye = frame.camera.xyz;
    let dir = normalize(h.xyz / h.w - eye);
    let wall = ice_room(px, 0.0);
    // Each ball crossed: where it is seen, its spread along the view, how strong at its nearest and
    // how far out it is crossed; its column and its body's; how thick it is there.
    var seen: array<vec4<f32>, VAPOUR_NEAR>;
    var ball: array<vec2<u32>, VAPOUR_NEAR>;
    var worn: array<vec4<f32>, VAPOUR_NEAR>;
    var tau: array<f32, VAPOUR_NEAR>;
    var n = 0u;
    var c = start_at;
    for (var guard = 0u; guard < 256u && c < end_at; guard++) {
        let ball_of = vapour_of(c);
        let start = c;
        c += ball_of.z;
        let round = vapour_row(start, 6);
        let along = dot(round.xyz, dir);
        if (along < -round.w || along - round.w > wall
            || dot(round.xyz, round.xyz) - along * along > round.w * round.w) {
            continue;
        }
        let from_rim = vapour_rim(u32(vapour_row(start, 7).z));
        for (var k = 0u; k < ball_of.z; k++) {
            let col = start + k;
            let s = vapour_row(col, 4);
            let b0 = -dot(s.xyz, dir);
            let off2 = dot(s.xyz, s.xyz) - b0 * b0;
            if (off2 > s.w * s.w || -b0 > wall + s.w || b0 > s.w || s.w <= 0.0) {
                continue;
            }
            let own = vapour_row(col, 5);
            // Squashed along the height, a round Gaussian.
            let squash = vec3<f32>(1.0, 1.0, own.x / max(own.y, 1e-4)) / own.x;
            let oo = -s.xyz * squash;
            let dd = dir * squash;
            let a = dot(dd, dd);
            let b = dot(oo, dd) / a;
            let spread = 1.0 / sqrt(a);
            let peak = exp(-0.5 * max(dot(oo, oo) - b * b * a, 0.0));
            let u0 = b / spread;
            let u1 = (wall + b) / spread;
            let e0 = puff_erf(u0 * 0.70710678);
            let e1 = puff_erf(u1 * 0.70710678);
            let share = 0.5 * (e1 - e0);
            // It ends at its reach: thinned to nothing there, not cut.
            let out = off2 / (s.w * s.w);
            let rim = 1.0 - smoothstep(from_rim, 1.0, out);
            let depth = own.z * peak * spread * 2.5066283 * share * rim;
            if (depth < VAPOUR_LEAST) {
                continue;
            }
            // Its middle as seen: the mean of the share of its curve in front of the wall.
            let mean = spread * 0.39894228 * (exp(-0.5 * u0 * u0) - exp(-0.5 * u1 * u1)) / max(share, 1e-4);
            let t = clamp(-b + mean, 0.02, wall);
            var slot = n;
            if (n == VAPOUR_NEAR) {
                var least = depth;
                for (var q = 0u; q < VAPOUR_NEAR; q++) {
                    if (tau[q] < least) {
                        least = tau[q];
                        slot = q;
                    }
                }
                if (slot == VAPOUR_NEAR) {
                    continue;
                }
            } else {
                n++;
            }
            seen[slot] = vec4<f32>(t, spread, peak * own.w * rim, out);
            ball[slot] = vec2<u32>(col, start);
            tau[slot] = depth;
        }
    }
    if (n == 0u) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var total = 0.0;
    for (var i = 0u; i < n; i++) {
        let s = seen[i];
        // How strong its body is there, of all its balls.
        var rho = 0.0;
        for (var k = 0u; k < n; k++) {
            if (ball[k].y == ball[i].y) {
                let d = s.x - seen[k].x;
                rho += seen[k].z * exp(-0.5 * d * d / (seen[k].y * seen[k].y));
            }
        }
        var body = vapour_row(ball[i].y, 7);
        let kind = u32(body.z);
        if (kind == PUFF_DUST) {
            // Dust as its main look: how far this ball stands alone in its body.
            body.y = vapour_row(ball[i].x, 3).w * VAPOUR_DUST_MAIN;
        }
        worn[i] = vapour_worn(eye + dir * s.x, rho, kind, vapour_of(ball[i].y).x, body, dir);
        if (vapour_frays(kind)) {
            // Its rim is ragged, further out where the noise is thick.
            tau[i] *= 1.0 - smoothstep(vapour_rim(kind), 1.0, s.w + (0.5 - worn[i].w) * VAPOUR_RAGGED);
        }
        // Smoke is as thick whatever share of it each ball holds, but for its thin edge.
        tau[i] *= worn[i].x * select(1.0, smokes_kind(kind).thick / max(rho, VAPOUR_SMOKE_THIN), vapour_smokes(kind));
        total += tau[i];
    }
    if (total < 1e-4) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let through = exp(-total);
    var light = vec3<f32>(0.0);
    var weight = 0.0;
    var hidden = 0.0;
    var mean = 0.0;
    for (var i = 0u; i < n; i++) {
        let s = seen[i];
        var front = 0.0;
        for (var k = 0u; k < n; k++) {
            if (k != i) {
                front += tau[k] * vapour_before((s.x - seen[k].x) * inverseSqrt(s.y * s.y + seen[k].y * seen[k].y + 1e-6));
            }
        }
        let kind = u32(vapour_row(ball[i].y, 7).z);
        let x = eye + dir * s.x;
        let off = dir * s.x - vapour_row(ball[i].x, 4).xyz;
        let foot = puff_body(vapour_of(ball[i].y).x);
        let w = exp(-front) * (1.0 - exp(-tau[i]));
        let hides = select(1.0, HAZE_HIDES, kind == PUFF_HAZE);
        light += w * vapour_lit(ball[i].x, kind, off, x.z - foot.z, worn[i], s.y, dir);
        weight += w;
        hidden += w * hides;
        mean += w * s.x;
    }
    // As opaque as all of them together, whatever the order.
    let keep = (1.0 - through) / max(weight, 1e-5);
    let shows = 1.0 - min(hidden * keep, 1.0);
    let at = eye + dir * mean / max(weight, 1e-5);
    var lit = light * keep * pre_exposure();
    if (frame.umbrae[0].w > 0.0) {
        lit *= umbra(at);
    }
    if (vapour_row(ball[0].y, 7).w < 0.5) {
        if (has(F_ATMOSPHERE)) {
            let air = aerial(vec3<f32>(0.0), at, dir);
            lit = lit * (aerial(vec3<f32>(1.0), at, dir) - air) + air * pre_exposure() * (1.0 - shows);
        } else {
            let fog = fog_amount(distance(at.xy, eye.xy));
            lit = lit * (1.0 - fog) + sky_colour(dir) * pre_exposure() * fog * (1.0 - shows);
        }
    }
    return vec4<f32>(min(lit, vec3<f32>(HDR_MOST)), shows);
}

// How many of the frame's pixels a side of the small picture's is, its slots across, and its slot's
// size.
fn vapour_block() -> i32 {
    return clamp((i32(frame.params.w) + VAPOUR_LINES / 2) / VAPOUR_LINES, 2, 4);
}

fn vapour_size() -> vec2<i32> {
    let b = vapour_block();
    return (vec2<i32>(frame.params.zw) + b - 1) / b;
}

fn vapour_origin(slot: u32) -> vec2<i32> {
    return vec2<i32>(i32(slot % 4u), i32(slot / 4u)) * vapour_size();
}

// A slot's pixel as the frame's: its block's middle.
fn vapour_px(clip: vec2<f32>, slot: u32) -> vec2<f32> {
    let texel = floor(clip - vec2<f32>(vapour_origin(slot)));
    let b = vapour_block();
    return min(texel * f32(b) + f32(b / 2) + 0.5, frame.params.zw - 0.5);
}

@fragment
fn fs_vapour(in: VapourOut) -> @location(0) vec4<f32> {
    return vapour_seen(vapour_px(in.clip.xy, in.balls.z), in.balls.x, in.balls.y);
}

// The small picture laid over the frame's: the four texels round a pixel by nearness and by how alike
// their depth is; a pixel at an edge none of them is like finds its own.
@fragment
fn fs_vapour_laid(in: VapourOut) -> PuffDrawn {
    let size = vapour_size();
    let origin = vapour_origin(in.balls.z);
    let b = vapour_block();
    let edge = vec2<i32>(frame.params.zw) - 1;
    let here = textureLoad(g_depth, vec2<i32>(in.clip.xy), 0);
    let at = (in.clip.xy - 0.5 - f32(b / 2)) / f32(b);
    let base = floor(at);
    let f = at - base;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let q = clamp(vec2<i32>(base) + o, vec2<i32>(0), size - 1);
        let gap = abs(textureLoad(g_depth, min(q * b + b / 2, edge), 0) - here);
        let near = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let w = near * exp(-gap / max(here * 0.04, 1e-7));
        sum += textureLoad(vapour_half, origin + q, 0) * w;
        weight += w;
    }
    var c: vec4<f32>;
    if (weight > 0.02) {
        c = sum / weight;
    } else {
        c = vapour_seen(in.clip.xy, in.balls.x, in.balls.y);
    }
    var out: PuffDrawn;
    out.colour = c;
    out.reactive = vec4<f32>(clamp((1.0 - c.a) * PUFF_REACTIVE, 0.0, 1.0));
    return out;
}
