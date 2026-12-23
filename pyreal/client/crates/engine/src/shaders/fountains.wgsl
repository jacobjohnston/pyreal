// Fountains (`fountains::frame_jets`) and a basin's water (`flags::POOL`), drawn with the ice
// over a copy of the frame behind them. The basin's water is still and clear: the floor under it
// seen through it, bent and a little drunk of its red, the room or the sky mirrored by Fresnel
// (what the frame shows along the reflected ray, else the probes' light), the lamps' and the
// sun's glints, and faint ripples, ringing out where a jet's water lands. A jet is strips of
// water along its path, each shaded as a round stream: what is behind it bent across it, the
// room mirrored at its edges, its glints, and a little white where air is caught in it. The
// column is whole; the crown falling from its top tears into drops as it falls.

struct Jet {
    // xyz where it leaves, w its radius there, metres.
    at: vec4<f32>,
    // xyz its speed, metres a second; w seconds to its end.
    v: vec4<f32>,
    // x its pull, metres a second a second, up positive; y how fast it swells, metres a second;
    // z a seed; w its kind (0 the column, 1 a stream of the crown, 2 a stream off a lip, 3 only a
    // ring, its length nothing) plus its flags (256: in a room) and from bit 9 the colour it leans
    // toward (five bits each of red, green, blue; 0 for clear), a whole number.
    more: vec4<f32>,
    // xyz where it lands, w how strongly it rings the water there (0: nowhere).
    land: vec4<f32>,
}

struct Jets {
    // x how many pieces, y the clock, seconds wrapped to ten minutes (f32 bits).
    head: vec4<u32>,
    piece: array<Jet>,
}

@group(3) @binding(16) var<storage, read> jets: Jets;

// A piece's rows along its path (`fountains::JET_ROWS`).
const JET_ROWS: u32 = 24u;
const JET_COLUMN: u32 = 0u;
const JET_CROWN: u32 = 1u;
const JET_INDOOR: u32 = 256u;
// How far a tinted stream's body and froth lean toward its colour.
const JET_HUE: vec2<f32> = vec2<f32>(0.75, 0.3);
// How much of a stream is white with the air caught in it: the column, the crown, a lip's.
const JET_WHITE: vec3<f32> = vec3<f32>(0.28, 0.45, 0.12);
const JET_WHITE_ALBEDO: vec3<f32> = vec3<f32>(0.75, 0.82, 0.86);
// How far the water bends what is behind it, metres along the bent ray.
const JET_BEND: f32 = 0.25;
// The crown's drops: how many a second of the water's own time, and how much of the stream
// they leave whole at the top and at the bottom.
const JET_DROPS: f32 = 28.0;
const JET_TORN: vec2<f32> = vec2<f32>(0.2, 0.62);
// How much wider than a stream its drops scatter, and their sizes, a share of its radius.
const JET_SCATTER: f32 = 2.5;
const JET_DROP_SIZE: vec2<f32> = vec2<f32>(0.45, 1.0);

// A basin's water: what a metre takes of each channel (clear water, a little green-blue), how
// much of its picture's hue it takes on, and how deep that hue is reached, metres.
const POOL_CLEAR: vec3<f32> = vec3<f32>(0.9, 0.35, 0.25);
const POOL_TINT: f32 = 0.35;
const POOL_HUE_DEPTH: f32 = 0.6;
// How much of retail's picture of the water shows under its surface, lit as the floor is, in
// clear water and in water seen only from above.
const POOL_PICTURE: f32 = 0.3;
const POOL_OPAQUE_PICTURE: f32 = 0.45;
// The least still water mirrors, so it reads as a mirror seen from above too, and how far the
// frame's edge is believed where the mirrored ray leaves the frame.
const POOL_MIRROR: f32 = 0.3;
const POOL_EDGE_BELIEF: f32 = 0.8;
// Water seen only from above (retail's opaque water, a tub's): how deep it is taken to be, metres.
const POOL_OPAQUE_DEPTH: f32 = 0.5;
// Water running down a slope (a wall fountain's stream): its streaks' size across and along,
// metres, how fast it runs, metres a second, their slope, and how much of it is white.
const POOL_RUN_CELL: vec2<f32> = vec2<f32>(0.12, 0.3);
const POOL_RUN_SPEED: f32 = 1.2;
const POOL_RUN_SLOPE: f32 = 0.35;
const POOL_RUN_WHITE: f32 = 0.45;
// How much of retail's own glow still water keeps, beside its picture's share, and running water.
const POOL_STILL_GLOW: f32 = 1.0;
const POOL_RUN_GLOW: f32 = 0.2;
// How much of retail's picture shows in running water.
const POOL_RUN_PICTURE: f32 = 0.4;
// Its picture runs with it, this many metres a repeat.
const POOL_RUN_REPEAT: f32 = 0.6;
// The deepest the view is taken to run through it, metres.
const POOL_DEEPEST: f32 = 1.5;
// The light it scatters back from inside, a share of what falls on it.
const POOL_SCATTER: vec3<f32> = vec3<f32>(0.01, 0.025, 0.03);
// A still pool's drift: its ripples' slope, and their size, metres.
const POOL_DRIFT: f32 = 0.025;
const POOL_DRIFT_CELL: f32 = 0.35;
// Rings where the water lands: their slope at the heart, metres between crests, how fast they
// run out, metres a second, how far they reach and fade over, metres.
const POOL_RING_SLOPE: f32 = 0.12;
const POOL_RING_LENGTH: f32 = 0.09;
const POOL_RING_SPEED: f32 = 0.35;
const POOL_RING_REACH: f32 = 0.9;
const POOL_RING_FADE: f32 = 0.25;
const POOL_INDEX: f32 = 1.33;
const POOL_F0: f32 = 0.02;

fn jet_clock() -> f32 {
    return bitcast<f32>(jets.head.y);
}

fn jet_hash(n: f32) -> f32 {
    return fract(sin(n * 12.9898 + 4.1414) * 43758.5453);
}

// Value noise along one line.
fn jet_noise(x: f32) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(jet_hash(i), jet_hash(i + 1.0), u);
}

// Value noise over a plane.
fn pool_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = vec4<f32>(
        jet_hash(i.x + i.y * 57.0),
        jet_hash(i.x + 1.0 + i.y * 57.0),
        jet_hash(i.x + (i.y + 1.0) * 57.0),
        jet_hash(i.x + 1.0 + (i.y + 1.0) * 57.0),
    );
    return mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
}

fn jet_at(j: Jet, t: f32) -> vec3<f32> {
    return j.at.xyz + j.v.xyz * t + vec3<f32>(0.0, 0.0, 0.5 * j.more.x * t * t);
}

// Where a world point lands on the target, in pixels, and its view depth (w); none behind.
fn pool_to_screen(p: vec3<f32>) -> vec4<f32> {
    let c = frame.view_proj * vec4<f32>(p, 1.0);
    if (c.w <= 1e-3) {
        return vec4<f32>(-1.0);
    }
    let ndc = c.xyz / c.w;
    return vec4<f32>((ndc.x * 0.5 + 0.5) * frame.params.z, (0.5 - ndc.y * 0.5) * frame.params.w,
                     c.z, c.w);
}

// What lies behind a surface at pixel `px` (`dist` along the view), seen along `bent` from
// `world` `reach` metres on: the frame there, where that is behind the surface, else straight
// behind it.
fn pool_behind(px: vec2<f32>, world: vec3<f32>, bent: vec3<f32>, reach: f32, dist: f32,
               most: f32) -> vec3<f32> {
    var uv = px / frame.params.zw;
    let s = pool_to_screen(world + bent * reach);
    if (s.w > 0.0) {
        let off = clamp(s.xy / frame.params.zw - uv, vec2<f32>(-most), vec2<f32>(most));
        if (ice_room((uv + off) * frame.params.zw, dist) > 0.0) {
            uv += off;
        }
    }
    return textureSampleLevel(ice_behind, samp_clamp, uv, 0.0).rgb;
}

// The frame along the reflected ray `r` from `p`, found by marching through the depth behind
// (rgb, and how far it is to be believed in a). Only what stands above `p` is found.
fn pool_mirror(p: vec3<f32>, r: vec3<f32>) -> vec4<f32> {
    var step = 0.08;
    var t = 0.04;
    var prev_t = 0.0;
    var last = vec4<f32>(0.0);
    for (var k = 0u; k < 20u; k++) {
        let q = p + r * t;
        let s = pool_to_screen(q);
        if (s.w <= 0.0 || s.x < 0.0 || s.y < 0.0 || s.x >= frame.params.z || s.y >= frame.params.w) {
            break;
        }
        // Where the ray leaves the frame, the frame's edge along it stands in.
        let uv_k = s.xy / frame.params.zw;
        last = vec4<f32>(textureSampleLevel(ice_behind, samp_clamp, uv_k, 0.0).rgb,
                         POOL_EDGE_BELIEF * smoothstep(0.0, 0.3, t));
        let d = textureLoad(g_depth, vec2<i32>(s.xy), 0);
        if (d > 0.0) {
            let behind = s.w - s.z / d;
            let at = ice_unproject(floor(s.xy) + 0.5, d);
            if (behind > 0.0 && behind < max(step * 3.0, 0.3) && at.z > p.z + 0.02) {
                var lo = prev_t;
                var hi = t;
                for (var b = 0u; b < 4u; b++) {
                    let mid = (lo + hi) * 0.5;
                    let sm = pool_to_screen(p + r * mid);
                    let dm = textureLoad(g_depth, vec2<i32>(clamp(sm.xy, vec2<f32>(0.0), frame.params.zw - 1.0)), 0);
                    if (dm > 0.0 && sm.w - sm.z / dm > 0.0) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let uv = pool_to_screen(p + r * hi).xy / frame.params.zw;
                let edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
                let c = textureSampleLevel(ice_behind, samp_clamp, uv, 0.0).rgb;
                return vec4<f32>(c, smoothstep(0.0, 0.06, edge) * (1.0 - f32(k) / 20.0 * 0.4));
            }
        }
        prev_t = t;
        t += step;
        step *= 1.3;
    }
    return last;
}

// What a surface of water at `world` facing `n` mirrors along `r`, pre-exposed: the sky outdoors,
// the room's light indoors, the probes' light where they are trusted.
fn pool_surround(world: vec3<f32>, n: vec3<f32>, r_in: vec3<f32>, indoor: bool) -> vec3<f32> {
    var r = r_in;
    var mirrored = frame.indoor_light.rgb;
    if (!indoor) {
        mirrored = frame.sky_light.rgb;
        if (!has(F_PHYSICAL)) {
            mirrored = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
        }
        if (frame.switches.x != 0u) {
            r.z = max(r.z, 0.1);
            if (has(F_ATMOSPHERE)) {
                mirrored = sky_radiance(r);
            } else {
                mirrored = sky_colour(r);
            }
        }
    }
    if (has(F_GI)) {
        let pl = probe_light(world + n * 0.3, r, indoor);
        mirrored = mix(mirrored, pl.rgb, pl.a * select(0.5, 0.85, indoor));
    }
    return mirrored * pre_exposure();
}

// The light falling on water at `world` (facing `n`): the sun's and the sky's outdoors, the
// room's indoors, and the lamps'; with the lamps' glints off it (pre-exposed).
struct PoolLight {
    falling: vec3<f32>,
    glints: vec3<f32>,
}

fn pool_light(world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, px: vec2<f32>, indoor: bool,
              shine: f32) -> PoolLight {
    var out: PoolLight;
    let pre = pre_exposure();
    let depth = view_depth_at(world);
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    var sun_vis = 0.0;
    if (!indoor) {
        sun_vis = 1.0;
        if (has(F_SHADOWS)) {
            sun_vis = sun_shadow(world, n, depth, px);
        }
    } else {
        sky = frame.indoor_light.rgb;
    }
    out.falling = sun * max(frame.sun_dir.z, 0.0) * sun_vis + sky;
    out.glints = vec3<f32>(0.0);
    if (has(F_LAMPS)) {
        let lamp = lamp_light(world, n, v, shine, vec3<f32>(POOL_F0), select(0u, G_INDOOR, indoor),
                              depth, px, false);
        out.falling += select(lamps_held(lamp.diffuse, out.falling), lamp.diffuse, indoor);
        out.glints = lamp.specular * pre;
    }
    if (has(F_GI)) {
        let pl = probe_light(world, n, indoor);
        out.falling = mix(out.falling, max(out.falling, pl.rgb), pl.a);
    }
    let ndl = dot(n, frame.sun_dir.xyz);
    if (!indoor && ndl > 0.0) {
        out.glints += ggx(n, v, frame.sun_dir.xyz, shine, vec3<f32>(POOL_F0)) * ndl * sun * sun_vis * pre;
    }
    out.falling *= pre;
    return out;
}

// A lit colour's own light seen through the air outdoors; `behind` came through it already.
fn pool_aired(c: vec3<f32>, behind: vec3<f32>, world: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let pre = pre_exposure();
    let own = c - behind;
    var aired = own;
    if (has(F_ATMOSPHERE)) {
        aired = aerial(own / max(pre, 1e-30), world, dir) * pre;
    } else {
        aired = mix(own, sky_colour(dir) * pre, fog_amount(distance(world.xy, frame.camera.xy)));
    }
    return behind + aired;
}

// The slope of a basin's water at `p`: its faint drift and the rings where jets land.
fn pool_slope(p: vec3<f32>, foot: f32) -> vec2<f32> {
    let clock = jet_clock();
    var slope = vec2<f32>(0.0);
    // Two drifting layers of noise, their slope by differences.
    let e = 0.05;
    for (var k = 0; k < 2; k++) {
        let cell = POOL_DRIFT_CELL * select(1.0, 0.43, k == 1);
        let drift = vec2<f32>(0.11, 0.07) * select(1.0, -1.3, k == 1) * clock;
        let q = (p.xy + drift) / cell;
        let h = pool_noise(q);
        slope += vec2<f32>(pool_noise(q + vec2<f32>(e, 0.0)) - h, pool_noise(q + vec2<f32>(0.0, e)) - h)
            / e * POOL_DRIFT;
    }
    // Rings: a pixel too coarse for them keeps none.
    let resolved = 1.0 - smoothstep(POOL_RING_LENGTH * 0.25, POOL_RING_LENGTH * 0.6, foot);
    if (resolved > 0.0) {
        let count = min(jets.head.x, arrayLength(&jets.piece));
        for (var k = 0u; k < count; k++) {
            let j = jets.piece[k];
            if (j.land.w <= 0.0 || abs(p.z - j.land.z) > 0.25) {
                continue;
            }
            let d = p.xy - j.land.xy;
            let r = length(d);
            if (r > POOL_RING_REACH) {
                continue;
            }
            let phase = (r - clock * POOL_RING_SPEED) / POOL_RING_LENGTH * 6.2831853 + j.more.z * 40.0;
            let amp = POOL_RING_SLOPE * j.land.w * exp(-r / POOL_RING_FADE)
                * smoothstep(0.0, 0.03, r) * (0.7 + 0.3 * sin(clock * 3.1 + j.more.z * 17.0));
            slope += d / max(r, 1e-4) * cos(phase) * amp * resolved;
        }
    }
    return slope;
}

// The ripples' two pictures (`water::Sim`): `frame.ripples.w` says which is current.
@group(3) @binding(17) var sim_first: texture_2d<f32>;
@group(3) @binding(18) var sim_second: texture_2d<f32>;

// The simulated water at `p` (as `water.wgsl`'s `ripple_at`): its slope (xy), and the froth
// round a wading body's legs and in its wake (w).
fn body_ripple(p: vec2<f32>) -> vec4<f32> {
    if (frame.ripples.w <= 0.0) {
        return vec4<f32>(0.0);
    }
    let rel = (p - frame.ripples.xy) / frame.ripples.z;
    if (any(rel <= vec2<f32>(0.02)) || any(rel >= vec2<f32>(0.98))) {
        return vec4<f32>(0.0);
    }
    let cell = 0.08;
    let uv = p / (cell * 256.0);
    let e = 1.0 / 256.0;
    let second = frame.ripples.w > 1.5;
    let here = select(textureSampleLevel(sim_first, samp_repeat, uv, 0.0),
                      textureSampleLevel(sim_second, samp_repeat, uv, 0.0), second);
    let x0 = select(textureSampleLevel(sim_first, samp_repeat, uv - vec2<f32>(e, 0.0), 0.0).r,
                    textureSampleLevel(sim_second, samp_repeat, uv - vec2<f32>(e, 0.0), 0.0).r, second);
    let x1 = select(textureSampleLevel(sim_first, samp_repeat, uv + vec2<f32>(e, 0.0), 0.0).r,
                    textureSampleLevel(sim_second, samp_repeat, uv + vec2<f32>(e, 0.0), 0.0).r, second);
    let y0 = select(textureSampleLevel(sim_first, samp_repeat, uv - vec2<f32>(0.0, e), 0.0).r,
                    textureSampleLevel(sim_second, samp_repeat, uv - vec2<f32>(0.0, e), 0.0).r, second);
    let y1 = select(textureSampleLevel(sim_first, samp_repeat, uv + vec2<f32>(0.0, e), 0.0).r,
                    textureSampleLevel(sim_second, samp_repeat, uv + vec2<f32>(0.0, e), 0.0).r, second);
    let edge = min(min(rel.x, rel.y), min(1.0 - rel.x, 1.0 - rel.y));
    let fade = smoothstep(0.02, 0.12, edge);
    return vec4<f32>(vec2<f32>(x1 - x0, y1 - y0) / (2.0 * cell) * fade, here.b * fade, here.a * fade);
}

// A model's water (`flags::BODY`, a pack's water ground): what a metre takes of red, green and
// blue, and its deep water's own colour, linear, by its terrain type: running water, the swamps,
// else a lake's (`water::default_looks`).
fn body_look(ground: u32) -> array<vec3<f32>, 2> {
    if (ground == 16u) {
        return array<vec3<f32>, 2>(vec3<f32>(0.5, 0.11, 0.08), vec3<f32>(0.015, 0.045, 0.045));
    }
    if (ground == 19u) {
        return array<vec3<f32>, 2>(vec3<f32>(0.95, 0.38, 0.5), vec3<f32>(0.012, 0.034, 0.026));
    }
    return array<vec3<f32>, 2>(vec3<f32>(0.42, 0.075, 0.055), vec3<f32>(0.010, 0.040, 0.050));
}

// A pond's small waves: which way each runs, metres crest to crest, and its slope.
const BODY_WAVES = array<vec4<f32>, 4>(
    vec4<f32>(0.82, 0.57, 1.9, 0.035),
    vec4<f32>(-0.31, 0.95, 1.15, 0.03),
    vec4<f32>(0.6, -0.8, 0.7, 0.025),
    vec4<f32>(-0.94, -0.34, 0.43, 0.02),
);
// How much slower a pond's waves run than deep water's.
const BODY_PACE: f32 = 0.35;
// A stream's pace, metres a second, the seconds each of its two blended phases runs, and its
// ripples' size along and across it, metres.
const BODY_FLOW: f32 = 0.9;
const BODY_FLOW_PHASE: f32 = 3.0;
const BODY_STREAM_CELL: vec2<f32> = vec2<f32>(0.55, 0.22);
// Foam gathers where it is shallower than this over the bank, metres; a stream also churns white
// where it runs this shallow.
const BODY_FOAM_DEPTH: f32 = 0.18;
const BODY_CHURN_DEPTH: f32 = 0.45;
// How far what is seen through it shifts, metres a metre of water for each unit of its ripples'
// slope, and through how much water at most.
const BODY_BEND: f32 = 1.2;
const BODY_BEND_DEEP: f32 = 1.5;
// How much more each metre of it takes than the land's water of its type: the bed dims within a
// metre or so, as standard water's does, its own colour standing in.
const BODY_MURK: f32 = 4.0;
// How bright the bed under it reads at a hand's depth and more, a share of its own.
const BODY_SILT: f32 = 0.45;
// How far under it the view is taken to run at most, metres.
const BODY_DEEPEST: f32 = 8.0;

// A wave's slope at `p`, a pixel `foot` metres across: none where the pixel is too coarse for it.
fn body_wave(w: vec4<f32>, p: vec2<f32>, t: f32, foot: f32) -> vec2<f32> {
    let k = 6.2831853 / w.z;
    let omega = sqrt(9.81 * k) * BODY_PACE;
    let seen = 1.0 - smoothstep(w.z * 0.25, w.z * 0.6, foot);
    return w.xy * w.w * cos(dot(w.xy, p) * k - omega * t) * seen;
}

// A stream's ripples at `p` carried `shift` metres down it (`flow`): streaks drawn out along it.
fn stream_ripples(p: vec2<f32>, flow: vec2<f32>, shift: f32) -> vec2<f32> {
    let side = vec2<f32>(-flow.y, flow.x);
    let q = vec2<f32>(dot(p, flow) - shift, dot(p, side)) / BODY_STREAM_CELL;
    let e = 0.1;
    var g = vec2<f32>(0.0);
    for (var k = 0; k < 2; k++) {
        let o = q * select(1.0, 2.3, k == 1) + f32(k) * 13.7;
        let h = pool_noise(o);
        let d = vec2<f32>(pool_noise(o + vec2<f32>(e, 0.0)) - h, pool_noise(o + vec2<f32>(0.0, e)) - h) / e;
        g += d * select(0.06, 0.03, k == 1);
    }
    // Back from the stream's frame to the world's.
    return flow * g.x / BODY_STREAM_CELL.x * 0.55 + side * g.y / BODY_STREAM_CELL.y * 0.22;
}

// What lies under a model's water at pixel `px` (at `world`, `dist` from the eye), its ripples'
// slope `tilt` shifting what is read by up to `thick` metres of water: the frame there, where that
// lies behind the surface and on the frame, else straight behind. Shifted by the slope alone, not
// along the bent ray, so the bed's own rough depth never shakes it.
fn body_behind(px: vec2<f32>, world: vec3<f32>, tilt: vec2<f32>, thick: f32, dist: f32) -> vec3<f32> {
    let uv = px / frame.params.zw;
    var off = vec2<f32>(0.0);
    let s = pool_to_screen(world + vec3<f32>(tilt * min(thick, BODY_BEND_DEEP), 0.0));
    if (s.w > 0.0) {
        off = clamp(s.xy / frame.params.zw - uv, vec2<f32>(-0.03), vec2<f32>(0.03));
        let to = uv + off;
        off *= smoothstep(0.0, 0.03, min(min(to.x, to.y), min(1.0 - to.x, 1.0 - to.y)));
        if (ice_room((uv + off) * frame.params.zw, dist) <= 0.0) {
            off = vec2<f32>(0.0);
        }
    }
    return textureSampleLevel(ice_behind, samp_clamp, uv + off, 0.0).rgb;
}

// A model's water at the fragment `in` (`flags::BODY`).
fn body_water(in: VsOut, m: Material, front: bool) -> vec4<f32> {
    let px = in.clip.xy;
    let eye = frame.camera.xyz;
    let to = in.world - eye;
    let dist = length(to);
    let dir = to / max(dist, 1e-4);
    let v = -dir;
    let indoor = (in.cell & 0xFFFFFFu) != 0u;
    let pre = pre_exposure();
    let t = jet_clock();
    let foot = dist * 2.0 * frame.cluster_z.w / frame.params.w;
    let look = body_look(m.views & 31u);
    let running = (m.flags & M_STREAM) != 0u;

    // How deep it is under this point, along the view and straight down.
    let thick = clamp(ice_room(px, dist), 0.0, BODY_DEEPEST);
    let below = thick * max(-dir.z, 0.05);

    // Its slope: a pond's waves and drifting ripples; a stream's ripples carried down it, two
    // phases blended so they never stretch where it bends.
    var slope = vec2<f32>(0.0);
    var flow = vec2<f32>(0.0, 1.0);
    if (running) {
        // Down the stream: the world's way along its picture's height.
        let dux = dpdx(in.uv);
        let duy = dpdy(in.uv);
        let det = dux.x * duy.y - dux.y * duy.x;
        let along = (dpdy(in.world) * dux.x - dpdx(in.world) * duy.x) / select(det, 1e-6, abs(det) < 1e-9);
        flow = normalize(select(along.xy, vec2<f32>(0.0, 1.0), length(along.xy) < 1e-6));
        let phase = fract(t / BODY_FLOW_PHASE);
        let a = stream_ripples(in.world.xy, flow, BODY_FLOW * BODY_FLOW_PHASE * phase);
        let b = stream_ripples(in.world.xy + 7.3, flow, BODY_FLOW * BODY_FLOW_PHASE * fract(phase + 0.5));
        let wa = 1.0 - abs(phase * 2.0 - 1.0);
        slope = mix(b, a, wa);
    } else {
        for (var k = 0; k < 4; k++) {
            slope += body_wave(BODY_WAVES[k], in.world.xy, t, foot);
        }
        slope += pool_slope(in.world, foot) * 0.6;
    }
    // Calmer over the shallows at its edge; stirred near the eye where a body wades.
    slope *= mix(0.35, 1.0, smoothstep(0.0, 0.3, below));
    let rip = body_ripple(in.world.xy);
    slope = slope * (1.0 - rip.z * 0.8) + rip.xy;
    let n = normalize(vec3<f32>(-slope, 1.0));
    let cos_v = saturate(dot(n, v));

    // The bed, bent through it and drunk by the water the light crosses down and back.
    let seen = body_behind(px, in.world, -slope * BODY_BEND, thick, dist);
    // The bed reads as silt under it, as the land's water's does, darker the deeper it lies.
    let silted = seen * mix(1.0, BODY_SILT, smoothstep(0.05, 0.6, below));
    let through = exp(-look[0] * BODY_MURK * (thick + below));
    let light = pool_light(in.world, n, v, px, indoor, 0.035);
    let deep = look[1] * light.falling;
    var body = silted * through + deep * (1.0 - through);

    // Foam: a lace over the shallows at the bank, and a stream's churn where it runs shallow.
    let lace = pool_noise(in.world.xy / 0.12 + vec2<f32>(t * 0.05, 0.0)) * 0.6
        + pool_noise(in.world.xy / 0.05 - vec2<f32>(0.0, t * 0.08)) * 0.4;
    var foam = (1.0 - smoothstep(0.01, BODY_FOAM_DEPTH, below)) * smoothstep(0.45, 0.75, lace);
    if (running) {
        let along = dot(in.world.xy, flow) - t * BODY_FLOW;
        let churn = pool_noise(vec2<f32>(along / 0.3, dot(in.world.xy, vec2<f32>(-flow.y, flow.x)) / 0.12));
        foam = max(foam, (1.0 - smoothstep(0.05, BODY_CHURN_DEPTH, below)) * smoothstep(0.55, 0.85, churn) * 0.7);
    }
    // Froth round a wading body's legs and in its wake: lace and flecks.
    foam = max(foam, min(rip.w, 1.0) * 0.6 * smoothstep(0.3, 0.6, lace));
    body = mix(body, JET_WHITE_ALBEDO * light.falling * 0.31831, foam * 0.6);

    // The world mirrored: the frame along the ray, else what surrounds it, by Fresnel.
    let r = reflect(dir, n);
    var mirrored = pool_surround(in.world, n, r, indoor);
    if (dist < 60.0) {
        let ssr = pool_mirror(in.world + n * 0.01, r);
        mirrored = mix(mirrored, ssr.rgb, ssr.a * (1.0 - smoothstep(40.0, 60.0, dist)));
    }
    let fresnel = (POOL_F0 + (1.0 - POOL_F0) * pow(1.0 - cos_v, 5.0)) * (1.0 - foam * 0.6);
    var c = mix(body, mirrored, fresnel) + light.glints * (1.0 - foam);
    if (!indoor) {
        c = pool_aired(c, seen * through, in.world, dir);
    }
    if (frame.umbrae[0].w > 0.0) {
        c *= umbra(in.world);
    }
    return vec4<f32>(min(c, vec3<f32>(HDR_MOST)), 1.0);
}

@fragment
fn fs_pool(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let m = materials[in.material];
    if (screened(in.clip.xy, in.fade)) {
        discard;
    }
    if ((m.flags & M_BODY) != 0u) {
        return body_water(in, m, front);
    }
    let px = in.clip.xy;
    let eye = frame.camera.xyz;
    let to = in.world - eye;
    let dist = length(to);
    let dir = to / max(dist, 1e-4);
    let v = -dir;
    let indoor = (in.cell & 0xFFFFFFu) != 0u;
    let pre = pre_exposure();
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    // A level face ripples.
    // Which way down the face, and across it, for water running down an upright one: by the
    // flat face, so the streaks keep their way where the model's normals bend.
    var flat = normalize(cross(dpdx(in.world), dpdy(in.world)));
    if (dot(flat, n) < 0.0) {
        flat = -flat;
    }
    var down = vec3<f32>(0.0, 0.0, -1.0) - flat * (-flat.z);
    if (length(down) < 1e-3) {
        down = vec3<f32>(0.0, 0.0, -1.0);
    }
    down = normalize(down);
    let across = cross(flat, down);
    let running = flat.z <= 0.7;
    var run_uv = in.uv;
    if (running) {
        run_uv = vec2<f32>(dot(in.world, across), dot(in.world, down) - jet_clock() * POOL_RUN_SPEED)
            / POOL_RUN_REPEAT;
    }
    let run_dx = dpdx(run_uv);
    let run_dy = dpdy(run_uv);
    var froth = 0.0;
    if (!running) {
        let foot = dist * 2.0 * frame.cluster_z.w / frame.params.w;
        let s = pool_slope(in.world, foot);
        n = normalize(vec3<f32>(-s, 1.0));
    } else {
        // Running down the face: streaks drawn out downhill, moving with the water.
        let q = vec2<f32>(dot(in.world, across) / POOL_RUN_CELL.x,
                          (dot(in.world, down) - jet_clock() * POOL_RUN_SPEED) / POOL_RUN_CELL.y);
        let e = 0.1;
        let h = pool_noise(q);
        let g = vec2<f32>(pool_noise(q + vec2<f32>(e, 0.0)) - h, pool_noise(q + vec2<f32>(0.0, e)) - h) / e;
        n = normalize(n + (across * g.x + down * g.y * 0.3) * POOL_RUN_SLOPE);
        froth = POOL_RUN_WHITE * smoothstep(0.35, 0.8, pool_noise(q * vec2<f32>(1.0, 0.5) + 17.0));
    }
    let cos_v = saturate(dot(n, v));

    // The floor under it, seen through it: bent, and drunk by the water the view crosses.
    // Retail's opaque water has nothing modelled under it: it is taken to be deep, its picture
    // its floor.
    let clear = (m.flags & M_TRANSLUCENT) != 0u;
    var thick = POOL_OPAQUE_DEPTH;
    if (clear) {
        thick = clamp(ice_room(px, dist), 0.0, POOL_DEEPEST);
    }
    let bent = refract(dir, n, 1.0 / POOL_INDEX);
    var seen = vec3<f32>(0.0);
    if (clear) {
        seen = pool_behind(px, in.world, bent, max(thick, 0.15), dist, 0.04);
    }
    // Its hue: the picture's, at its coarsest, as much as POOL_TINT.
    var hue = vec3<f32>(0.14, 0.45, 1.0);
    var picture = m.base_color.rgb;
    if ((m.flags & M_HAS_BASE) != 0u) {
        let pic = textureSampleLevel(textures[m.tex_base], samp_repeat, in.uv, 6.0).rgb;
        hue = clamp(pic / max(max(pic.r, max(pic.g, pic.b)), 1e-3), vec3<f32>(0.05), vec3<f32>(1.0));
        picture = textureSampleGrad(textures[m.tex_base], samp_repeat, run_uv + (n.xy - normalize(in.normal).xy) * 0.3, run_dx * mip_scale(), run_dy * mip_scale()).rgb;
    }
    let extinction = mix(POOL_CLEAR, -log(hue) / POOL_HUE_DEPTH, POOL_TINT);
    let through = exp(-extinction * thick);
    let light = pool_light(in.world, n, v, px, indoor, 0.04);
    if (!clear) {
        seen = picture * light.falling * 0.31831;
    }
    var body = seen * through + POOL_SCATTER * light.falling * (1.0 - exp(-3.0 * thick));
    let shown = select(select(POOL_OPAQUE_PICTURE, POOL_PICTURE, clear), POOL_RUN_PICTURE, running);
    body = mix(body, picture * light.falling * 0.31831, shown);
    body = mix(body, JET_WHITE_ALBEDO * light.falling * 0.31831, froth);
    // Retail's own glow, some of it, so the water shows in a dark room.
    let glow = select(POOL_STILL_GLOW * shown, POOL_RUN_GLOW, running);
    body += glow_of(mix(picture, JET_WHITE_ALBEDO * 0.3, froth), m.emissive.x * glow) * pre_exposure();

    // The room above it, mirrored: what the frame shows along the ray, else what surrounds it.
    let r = reflect(dir, n);
    var mirrored = pool_surround(in.world, n, r, indoor);
    if (dist < 40.0 && !running) {
        let ssr = pool_mirror(in.world + n * 0.01, r);
        mirrored = mix(mirrored, ssr.rgb, ssr.a * (1.0 - smoothstep(25.0, 40.0, dist)));
    }
    var fresnel = POOL_F0 + (1.0 - POOL_F0) * pow(1.0 - cos_v, 5.0);
    if (running) {
        fresnel *= 0.5;
    } else {
        fresnel = max(fresnel, POOL_MIRROR);
    }
    var c = mix(body, mirrored, fresnel) + light.glints;
    if (!indoor) {
        c = pool_aired(c, seen * through, in.world, dir);
    }
    if (frame.umbrae[0].w > 0.0) {
        c *= umbra(in.world);
    }
    return vec4<f32>(min(c, vec3<f32>(HDR_MOST)), 1.0);
}

struct JetOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // Across the strip, -1 to 1; seconds along its path.
    @location(1) across: f32,
    @location(2) t: f32,
    // Its sideways axis and which way the water runs there.
    @location(3) side: vec3<f32>,
    @location(4) along: vec3<f32>,
    // How much of the strip's width is water (a strip widened to a pixel is thinner).
    @location(5) cover: f32,
    @location(6) @interpolate(flat) index: u32,
}

@vertex
fn vs_jet(@builtin(vertex_index) vi: u32, @builtin(instance_index) n: u32) -> JetOut {
    let j = jets.piece[n];
    let row = vi / 6u;
    let corner = vi % 6u;
    // Two triangles a row: (along, across).
    let c = array<vec2<u32>, 6>(vec2<u32>(0u, 0u), vec2<u32>(0u, 1u), vec2<u32>(1u, 0u),
                                vec2<u32>(1u, 0u), vec2<u32>(0u, 1u), vec2<u32>(1u, 1u));
    let k = c[corner];
    let t = f32(row + k.x) / f32(JET_ROWS) * j.v.w;
    let p = jet_at(j, t);
    var along = j.v.xyz + vec3<f32>(0.0, 0.0, j.more.x * t);
    if (length(along) < 1e-3) {
        along = vec3<f32>(0.0, 0.0, 1.0);
    }
    along = normalize(along);
    let to_eye = frame.camera.xyz - p;
    let dist = length(to_eye);
    var side = cross(along, to_eye / max(dist, 1e-4));
    if (length(side) < 1e-4) {
        side = vec3<f32>(1.0, 0.0, 0.0);
    }
    side = normalize(side);
    let radius = j.at.w + j.more.y * t;
    // At least a pixel and a half across; the crown's wide enough for its drops to scatter.
    let foot = dist * 2.0 * frame.cluster_z.w / frame.params.w;
    let spread = select(1.0, JET_SCATTER, u32(j.more.w + 0.5) % 256u == JET_CROWN);
    let drawn = max(radius * spread, foot * 0.75);
    let u = f32(k.y) * 2.0 - 1.0;
    let w = p + side * u * drawn;
    var out: JetOut;
    out.clip = frame.view_proj * vec4<f32>(w, 1.0);
    out.world = w;
    out.across = u;
    out.t = t;
    out.side = side;
    out.along = along;
    out.cover = radius * spread / drawn;
    out.index = n;
    return out;
}

struct JetFrag {
    @location(0) colour: vec4<f32>,
    @location(1) reactive: vec4<f32>,
}

@fragment
fn fs_jet(in: JetOut) -> JetFrag {
    let j = jets.piece[in.index];
    let word = u32(j.more.w + 0.5);
    let kind = word & 0xFFu;
    let indoor = (word & JET_INDOOR) != 0u;
    var u = in.across;
    let share = in.t / max(j.v.w, 1e-4);
    let seed = j.more.z;
    // The water's own time: born this long ago, so its features run along with it.
    let born = jet_clock() - in.t;
    var cover = in.cover;
    var thin = 1.0;
    var white = JET_WHITE.z;
    if (kind == JET_COLUMN) {
        white = JET_WHITE.x;
        cover *= smoothstep(0.0, 0.03, share);
    } else if (kind == JET_CROWN) {
        white = JET_WHITE.y;
        // Torn into drops as it falls, rounder the further.
        let x = born * JET_DROPS + seed * 97.0;
        let id = floor(x);
        let torn = mix(JET_TORN.x, JET_TORN.y, smoothstep(0.0, 0.8, share));
        let loose = smoothstep(0.05, 0.3, share);
        // Each drop a bead of its own size, off to one side of the stream, round at its ends;
        // the stream whole near the top.
        let size = mix(1.0, mix(JET_DROP_SIZE.x, JET_DROP_SIZE.y, jet_hash(id + 7.1)), loose);
        let off = (jet_hash(id + 3.7) * 2.0 - 1.0) * (JET_SCATTER - size) * loose;
        u = (u * JET_SCATTER - off) / size;
        let bead = 1.0 - abs(fract(x) * 2.0 - 1.0);
        let round = 1.0 - (1.0 - bead) * (1.0 - bead) * loose - u * u;
        let kept = mix(1.0, step(torn, jet_hash(id)), loose);
        cover *= kept * smoothstep(0.0, 0.3, round);
        cover *= smoothstep(0.0, 0.06, share);
        thin = size;
    }
    if (abs(u) >= 1.0) {
        discard;
    }
    cover *= 1.0 - smoothstep(0.7, 1.0, abs(u));
    if (j.land.w <= 0.0) {
        cover *= 1.0 - smoothstep(0.7, 1.0, share);
    }
    if (cover < 0.01) {
        discard;
    }
    let eye = frame.camera.xyz;
    let to = in.world - eye;
    let dist = length(to);
    let dir = to / max(dist, 1e-4);
    let v = -dir;
    // A round stream: its face turns from the eye to the side across the strip.
    let facing = normalize(v - in.along * dot(v, in.along));
    let n = normalize(in.side * u + facing * sqrt(max(1.0 - u * u, 0.0)));
    let cos_v = saturate(dot(n, v));
    let px = in.clip.xy;
    let pre = pre_exposure();

    // Behind it, bent across it.
    let bent = refract(dir, n, 1.0 / POOL_INDEX);
    let seen = pool_behind(px, in.world, bent, JET_BEND, dist, 0.03);
    // Air caught in it, more in places, running with the water.
    let froth = white * (0.6 + 0.8 * jet_noise(born * 6.0 + u * 2.0 + seed * 31.0));
    let light = pool_light(in.world, n, v, px, indoor, 0.03);
    let thick = 2.0 * j.at.w * thin * sqrt(max(1.0 - u * u, 0.0));
    var tint = exp(-POOL_CLEAR * thick * 4.0);
    var froth_albedo = JET_WHITE_ALBEDO;
    let hue_bits = (word >> 9u) & 0x7FFFu;
    if (hue_bits != 0u) {
        let hue = vec3<f32>(f32((hue_bits >> 10u) & 31u), f32((hue_bits >> 5u) & 31u), f32(hue_bits & 31u)) / 31.0;
        tint *= mix(vec3<f32>(1.0), hue, JET_HUE.x);
        froth_albedo *= mix(vec3<f32>(1.0), hue, JET_HUE.y);
    }
    let body = mix(seen * tint, froth_albedo * light.falling * 0.31831, froth);
    let r = reflect(dir, n);
    let mirrored = pool_surround(in.world, n, r, indoor);
    let fresnel = POOL_F0 + (1.0 - POOL_F0) * pow(1.0 - cos_v, 5.0);
    var c = mix(body, mirrored, fresnel) + light.glints;
    if (!indoor) {
        c = pool_aired(c, seen * tint * (1.0 - froth), in.world, dir);
    }
    var out: JetFrag;
    out.colour = vec4<f32>(min(c, vec3<f32>(HDR_MOST)) * cover, cover);
    out.reactive = vec4<f32>(cover * 0.8);
    return out;
}
