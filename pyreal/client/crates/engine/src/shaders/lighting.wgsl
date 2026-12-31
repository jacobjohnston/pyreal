// Deferred lighting: the sun and the sky's light on every G-buffer pixel, seen through the air,
// and the heavens where there is nothing, into the HDR target (pre-exposed).

@group(1) @binding(0) var g_albedo: texture_2d<f32>;
@group(1) @binding(1) var g_normal: texture_2d<f32>;
@group(1) @binding(2) var g_material: texture_2d<f32>;
@group(1) @binding(3) var g_depth: texture_depth_2d;
@group(1) @binding(4) var cloud_picture: texture_2d<f32>;
@group(1) @binding(5) var cloud_shadows: texture_2d<f32>;
// Each pixel's material, for a face's light through skin.
@group(1) @binding(6) var g_ids: texture_2d<u32>;
// What changes slowly over the wet ground, half size (wet_ground.wgsl).
@group(1) @binding(8) var wet_ground: texture_2d<f32>;
//@lamps-apart
// The lamps' light on each pixel where a pass of its own finds it (`fs_lamps`): diffuse and
// specular at the frame's exposure, and the glow round a lamp's own glass and flame.
@group(1) @binding(9) var lamps_diffuse: texture_2d<f32>;
@group(1) @binding(10) var lamps_specular: texture_2d<f32>;
@group(1) @binding(11) var lamps_glow: texture_2d<f32>;
//@end

// A face's skin: how far the sun's light reaches round past its shadow edge, and its colour there
// (light that has passed through skin comes out red).
const SKIN_WRAP: f32 = 0.35;
const SKIN_THROUGH: vec3<f32> = vec3<f32>(0.75, 0.32, 0.22);
// An eye's catchlight: how bright, and how small (higher is smaller).
const EYE_CATCH: f32 = 6.0;
const EYE_CATCH_SHARP: f32 = 120.0;
// What stands over the ground round the eye (rain.wgsl).
@group(3) @binding(10) var shelter_map: texture_depth_2d;
// The highest and the lowest of it round each metre (roofs.wgsl).
@group(3) @binding(23) var roofs: texture_2d<f32>;
// The prints trodden into the snow round the eye (snow.rs): the dent and the heap round it.
@group(3) @binding(14) var trail_map: texture_2d<f32>;

// The roughness ice's sheen fades in over and out over: smoother is a glaze, a mirror or water,
// rougher is stone.
const SHEEN_ROUGH: vec4<f32> = vec4<f32>(0.18, 0.24, 0.34, 0.42);
// How strongly smooth room walls mirror the room, over a plain surface's Fresnel.
const ROOM_SHEEN: f32 = 6.0;

// The roughness smooth metal's mirror of what stands round it fades out over: rougher metal
// mirrors only the plain light round it.
const METAL_MIRROR_ROUGH: vec2<f32> = vec2<f32>(0.12, 0.3);
// How much nearer a traced ray's hit must be than the frame's to stand in front of it, metres.
const MIRROR_NEARER: f32 = 0.25;
// How much of the probes' light a room's surfaces give back, for what a mirror shows where neither
// the frame nor a traced ray says.
const ROOM_REFLECTANCE: f32 = 0.3;
// Last frame's picture before the water (scene units at last frame's exposure), and the mirrors'
// traced rays (rgb: what each met, scene units; a: how far, 0 for nothing).
@group(3) @binding(13) var last_frame: texture_2d<f32>;
@group(3) @binding(20) var mirror_rays: texture_2d<f32>;
// What each mirror pixel gave back last frame (rgb, scene units; a: its view depth, 0 for none).
@group(1) @binding(7) var mirror_before: texture_2d<f32>;
// The share of what a mirror shows taken afresh each frame; the rest is last frame's, so the
// fine detail it shimmers over settles.
const MIRROR_NEW: f32 = 0.2;
// What this pixel's mirror shows, kept for the next frame.
var<private> mirror_kept: vec4<f32> = vec4<f32>(0.0);

// Where `world` lay in last frame's pictures, 0..1 across, with its view depth then (z), as they
// were drawn: shifted by last frame's jitter. A z of 0 for behind the eye.
fn last_uv(world: vec3<f32>) -> vec3<f32> {
    let h = frame.prev_view_proj * vec4<f32>(world, 1.0);
    if (h.w <= 1e-3) {
        return vec3<f32>(0.0);
    }
    let ndc = h.xy / h.w + frame.mip.zw;
    return vec3<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, h.w);
}

// What a mirror at `world` gives back (`now`), blended with what it gave there last frame: last
// frame's read over the pixel and its four neighbours where they lay at the same depth and near
// the middle's colour, so the fine noise settles and the mirror's edges keep.
fn mirror_steady(world: vec3<f32>, now: vec3<f32>) -> vec3<f32> {
    var out = now;
    let at = last_uv(world);
    if (at.z > 0.0 && all(at.xy > vec2<f32>(0.0)) && all(at.xy < vec2<f32>(1.0))) {
        let texel = 1.0 / vec2<f32>(textureDimensions(mirror_before));
        let mid = textureSampleLevel(mirror_before, samp_clamp, at.xy, 0.0);
        let near = 0.03 * at.z + 0.02;
        if (mid.a > 0.0 && abs(mid.a - at.z) < near) {
            var sum = mid.rgb * 2.0;
            var weight = 2.0;
            let offsets = array<vec2<f32>, 4>(vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0),
                                               vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0));
            for (var k = 0u; k < 4u; k++) {
                let b = textureSampleLevel(mirror_before, samp_clamp, at.xy + offsets[k] * texel, 0.0);
                let alike = 1.0 / (1.0 + 4.0 * abs(luma(b.rgb) - luma(mid.rgb)) / (luma(mid.rgb) + 1e-3));
                let w = select(0.0, alike, b.a > 0.0 && abs(b.a - at.z) < near);
                sum += b.rgb * w;
                weight += w;
            }
            // Held under a few times `now`, so nothing bright lingers, but not pulled up by a
            // glint: the blend weighs each by how bright it is, so a lone spark barely shows.
            let held = min(sum / weight, now * 3.0 + vec3<f32>(1e-4));
            let wn = MIRROR_NEW / (1.0 + luma(now));
            let wh = (1.0 - MIRROR_NEW) / (1.0 + luma(held));
            out = (now * wn + held * wh) / (wn + wh);
        }
    }
    mirror_kept = vec4<f32>(out, (frame.view_proj * vec4<f32>(world, 1.0)).w);
    return out;
}

// What a mirror shows along a ray: its colour, how far it is believed, and how far off it stands.
struct Mirrored {
    colour: vec3<f32>,
    trust: f32,
    far: f32,
}

// What a mirror at `p` shows along `r` in the frame: where the depth buffer's surfaces meet the
// ray, last frame's picture of that point.
fn frame_mirror(p: vec3<f32>, r: vec3<f32>, noise: f32) -> Mirrored {
    if (!has(F_LAST_FRAME)) {
        return Mirrored(vec3<f32>(0.0), 0.0, 0.0);
    }
    var step = 0.08;
    var t = 0.04 + step * noise;
    var last = 0.0;
    for (var k = 0u; k < 20u; k++) {
        let c = frame.view_proj * vec4<f32>(p + r * t, 1.0);
        if (c.w <= 1e-3) {
            break;
        }
        let s = vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5) * frame.params.zw;
        if (any(s < vec2<f32>(0.0)) || any(s >= frame.params.zw)) {
            break;
        }
        let d = textureLoad(g_depth, vec2<i32>(s), 0);
        if (d > 0.0) {
            let behind = c.w - c.z / d;
            if (behind > 0.0 && behind < max(step * 2.0, 0.3)) {
                // Narrowed down between the last step and this one.
                var lo = last;
                var hi = t;
                for (var b = 0u; b < 4u; b++) {
                    let mid = (lo + hi) * 0.5;
                    let cm = frame.view_proj * vec4<f32>(p + r * mid, 1.0);
                    let sm = vec2<f32>(cm.x / cm.w * 0.5 + 0.5, 0.5 - cm.y / cm.w * 0.5) * frame.params.zw;
                    let dm = textureLoad(g_depth, vec2<i32>(clamp(sm, vec2<f32>(0.0), frame.params.zw - 1.0)), 0);
                    if (dm > 0.0 && cm.w - cm.z / dm > 0.0) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let at = last_uv(p + r * hi);
                if (at.z <= 0.0) {
                    break;
                }
                let uv = at.xy;
                let edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
                if (edge <= 0.0) {
                    break;
                }
                let seen = textureSampleLevel(last_frame, samp_clamp, uv, 0.0).rgb / max(pre_exposure(), 1e-6);
                return Mirrored(seen, smoothstep(0.0, 0.06, edge) * (1.0 - f32(k) / 40.0), hi);
            }
        }
        last = t;
        t += step;
        step *= 1.3;
    }
    return Mirrored(vec3<f32>(0.0), 0.0, 0.0);
}

// How far smooth metal's ray is spread by its roughness: not at all below 0.06, where any spread
// is only noise, nor on a mirror, whose roughness there is mostly fine detail within the pixel.
fn mirror_spread(rough: f32, mirror: bool) -> f32 {
    return select(rough * 0.4 * smoothstep(0.06, 0.12, rough), 0.0, mirror);
}

// What a mirror at `p` facing `n` shows along `r`: the frame's, else (or where it stands nearer,
// off screen or behind what the frame shows) what the traced ray met.
fn mirror_seen(p: vec3<f32>, n: vec3<f32>, r: vec3<f32>, px: vec2<i32>, noise: f32) -> Mirrored {
    let s = frame_mirror(p + n * 0.02, r, noise);
    if (has(F_MIRROR_RAYS)) {
        let t = textureLoad(mirror_rays, px, 0);
        if (t.w > 0.0 && (s.trust <= 0.0 || t.w < s.far * 0.85 - MIRROR_NEARER)) {
            return Mirrored(t.rgb, 1.0, t.w);
        }
        if (t.w > 0.0) {
            return Mirrored(mix(t.rgb, s.colour, s.trust), 1.0, s.far);
        }
    }
    return s;
}

// How much of a sheen a surface of `rough` keeps.
fn sheen_of(rough: f32) -> f32 {
    return smoothstep(SHEEN_ROUGH.x, SHEEN_ROUGH.y, rough) * (1.0 - smoothstep(SHEEN_ROUGH.z, SHEEN_ROUGH.w, rough));
}

// The room a smooth room surface at `p` mirrors along `r`: the frame's surfaces found by marching
// the depth buffer, their pictures in the room's `light` (rgb, and how far it is believed in a).
fn room_mirror(p: vec3<f32>, r: vec3<f32>, light: vec3<f32>, noise: f32) -> vec4<f32> {
    var step = 0.3;
    var t = 0.15 + step * noise;
    for (var k = 0u; k < 14u; k++) {
        let c = frame.view_proj * vec4<f32>(p + r * t, 1.0);
        if (c.w <= 1e-3) {
            break;
        }
        let s = vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5) * frame.params.zw;
        if (any(s < vec2<f32>(0.0)) || any(s >= frame.params.zw)) {
            break;
        }
        let d = textureLoad(g_depth, vec2<i32>(s), 0);
        if (d > 0.0) {
            let behind = c.w - c.z / d;
            if (behind > 0.0 && behind < max(step * 2.0, 0.4)) {
                let edge = min(min(s.x, s.y), min(frame.params.z - s.x, frame.params.w - s.y)) / frame.params.w;
                let seen = textureLoad(g_albedo, vec2<i32>(s), 0).rgb * light;
                return vec4<f32>(seen, smoothstep(0.0, 0.08, edge) * (1.0 - f32(k) / 28.0));
            }
        }
        t += step;
        step *= 1.35;
    }
    return vec4<f32>(0.0);
}

// How deep a whole print goes, and how high the heap round one stands, metres.
const PRINT_DEPTH: f32 = 0.04;
const PRINT_HEAP: f32 = 0.018;
// The fresh snow's colour, linear.
const FRESH_SNOW: vec3<f32> = vec3<f32>(0.80, 0.83, 0.88);
// The slope (the face's up) lying snow slides off below and holds whole above, and how much of a
// top it covers.
const LIE_SHED: vec2<f32> = vec2<f32>(0.42, 0.62);
const LIE_MOST: f32 = 0.9;

// Where render-space `p` falls on the trail map, 0..1 across (north up), and how far toward its
// edge (0 the middle, 1 the edge).
fn trail_uv(p: vec2<f32>) -> vec3<f32> {
    let s = (p - frame.trail.xy) / frame.trail.z;
    return vec3<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5, max(abs(s.x), abs(s.y)));
}

// The trodden snow's height at render-space `p` against the untrodden, metres, and its dent.
fn trail_height(p: vec2<f32>) -> vec2<f32> {
    let t = textureSampleLevel(trail_map, air_sampler, trail_uv(p).xy, 0.0).rg;
    return vec2<f32>(t.y * PRINT_HEAP - t.x * PRINT_DEPTH, t.x);
}

// The prints at `p` on snowy ground: how the ground bends there (xy, east and north), how much
// of the floor of a print is shaded from the sky (z), and how much of the sun the print's own
// walls keep off it (w).
fn trail_at(p: vec2<f32>) -> vec4<f32> {
    if (frame.trail.z <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let e = trail_uv(p);
    if (e.z >= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let fade = 1.0 - smoothstep(0.8, 1.0, e.z);
    let texel = 2.0 * frame.trail.z / f32(textureDimensions(trail_map).x);
    let h = trail_height(p);
    let hx = trail_height(p + vec2<f32>(texel, 0.0)).x - trail_height(p - vec2<f32>(texel, 0.0)).x;
    let hy = trail_height(p + vec2<f32>(0.0, texel)).x - trail_height(p - vec2<f32>(0.0, texel)).x;
    let slope = vec2<f32>(hx, hy) / (2.0 * texel);
    // Toward the sun across the map: what of the trodden snow stands over the line to it.
    var lit = 1.0;
    let sun = frame.sun_dir.xyz;
    let flat_len = length(sun.xy);
    if (sun.z > 0.03 && flat_len > 1e-3 && h.y > 0.02) {
        let rise = sun.z / flat_len;
        let toward = sun.xy / flat_len;
        var over = 0.0;
        for (var k = 1; k <= 5; k++) {
            let d = f32(k) * texel * 1.5;
            over = max(over, trail_height(p + toward * d).x - (h.x + d * rise));
        }
        lit = 1.0 - smoothstep(0.0, 0.01, over);
    }
    return vec4<f32>(slope * fade, h.y * fade, mix(1.0, lit, fade));
}

// Snow crystals glinting at `p` when they mirror the sun toward `v`, a pixel `foot` metres across:
// how bright.
fn snow_glint(p: vec2<f32>, v: vec3<f32>, foot: f32) -> f32 {
    let cell = 0.02;
    let o = origin_cells(cell);
    let q = p / cell + o.zw;
    let id = vec2<i32>(floor(q)) + vec2<i32>(o.xy);
    if (land_hash(id) < 0.97) {
        return 0.0;
    }
    let facet = normalize(vec3<f32>(land_hash(id + vec2<i32>(91, 37)) - 0.5,
                                    land_hash(id + vec2<i32>(13, 71)) - 0.5, 0.45));
    let half_v = normalize(frame.sun_dir.xyz + v);
    let g = pow(max(dot(facet, half_v), 0.0), 600.0);
    let seen = clamp(cell / max(foot, 1e-4), 0.0, 1.0);
    return g * seen * seen;
}

// How much of the sun reaches `world` past the clouds: their shadow map read where the sun's line
// from it meets their base, none past the map's reach; under a closed sky the same everywhere.
fn cloud_shadow(world: vec3<f32>) -> f32 {
    let m = air.cloud_shadow;
    let sun = frame.sun_dir.xyz;
    if (air.cloud.x <= 0.0 || m.w <= 0.0 || sun.z < 0.05) {
        return 1.0;
    }
    let q = world.xy + sun.xy * ((frame.camera.z + air.cloud.z - world.z) / sun.z);
    let uv = (q - m.xy) / (2.0 * m.z) + 0.5;
    let edge = 1.0 - smoothstep(0.4, 0.5, max(abs(uv.x - 0.5), abs(uv.y - 0.5)));
    let through = textureSampleLevel(cloud_shadows, air_sampler, vec2<f32>(uv.x, 1.0 - uv.y), 0.0).r;
    let closed = bitcast<f32>(air.deck_info.y);
    return 1.0 - m.w * mix(edge * (1.0 - through), 1.0, closed);
}

// The volumetric clouds over pixel `p`, enlarged from their half-size picture and softened over
// a texel each way, which hides their steps' steady offsets: premultiplied light, and cover.
fn cloud_cover(p: vec2<f32>) -> vec4<f32> {
    // Their picture is drawn without the jitter: read it where this frame's pixel looks.
    let uv = p / frame.params.zw + vec2<f32>(-frame.jitter.x, frame.jitter.y) * 0.5;
    let texel = 0.5 / vec2<f32>(textureDimensions(cloud_picture));
    var c = textureSampleLevel(cloud_picture, air_sampler, uv, 0.0);
    c += textureSampleLevel(cloud_picture, air_sampler, uv + texel, 0.0);
    c += textureSampleLevel(cloud_picture, air_sampler, uv - texel, 0.0);
    c += textureSampleLevel(cloud_picture, air_sampler, uv + vec2<f32>(texel.x, -texel.y), 0.0);
    c += textureSampleLevel(cloud_picture, air_sampler, uv + vec2<f32>(-texel.x, texel.y), 0.0);
    return c * 0.2;
}

// Pixel `p`'s device coordinates.
fn pixel_ndc(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x / frame.params.z * 2.0 - 1.0, 1.0 - p.y / frame.params.w * 2.0);
}

// The world point under pixel `p` at depth `d`.
fn unproject(p: vec2<f32>, d: f32) -> vec3<f32> {
    let h = frame.inv_view_proj * vec4<f32>(pixel_ndc(p), d, 1.0);
    return h.xyz / h.w;
}

// A value noise over the plane, 0 to 1, for the ambience's swirl.
fn swirl_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = vec4<f32>(
        dot(i, vec2<f32>(127.1, 311.7)),
        dot(i + vec2<f32>(1.0, 0.0), vec2<f32>(127.1, 311.7)),
        dot(i + vec2<f32>(0.0, 1.0), vec2<f32>(127.1, 311.7)),
        dot(i + vec2<f32>(1.0, 1.0), vec2<f32>(127.1, 311.7)),
    );
    let r = fract(sin(h) * 43758.5453);
    return mix(mix(r.x, r.y, u.x), mix(r.z, r.w, u.x), u.y);
}

// The sky seen along `dir` under the ambience the eye stands in: its colours overhead and at the
// horizon at the sky's own brightness, turning slowly about the zenith in billows when it swirls.
fn ambience_sky(dir: vec3<f32>, sky: vec3<f32>) -> vec3<f32> {
    let share = frame.ambience_zenith.w;
    if (share <= 0.0) {
        return sky;
    }
    let up = clamp(dir.z, 0.0, 1.0);
    var tint = mix(frame.ambience_horizon.rgb, frame.ambience_zenith.rgb, smoothstep(0.0, 0.7, up));
    let swirl = frame.ambience_horizon.w;
    if (swirl > 0.0) {
        // A spiral: the turn grows toward the horizon, so the billows wind about the zenith.
        let r = length(dir.xy) / (dir.z + 0.35);
        let turn = frame.sun_light.w * 0.012 + r * 1.6;
        let c = cos(turn);
        let s = sin(turn);
        let q = vec2<f32>(c * dir.x - s * dir.y, s * dir.x + c * dir.y) / (dir.z + 0.35);
        let n = swirl_noise(q * 2.2) * 0.65 + swirl_noise(q * 5.1 + 7.0) * 0.35;
        tint *= mix(1.0, 0.35 + 1.3 * n, swirl);
    }
    return mix(sky, tint * luma(sky), share);
}

// How far the upscaler should trust this frame over its history at the pixel being lit: the drops'
// rings on wet ground, which come and go within a few frames.
var<private> drop_mark: f32 = 0.0;
// How bright a splash is over a ring on the film, and the most `drops` comes to.
const SPLASH_LIGHT: f32 = 2.4;
const DROPS_MOST: f32 = 3.5;

struct LitOut {
    @location(0) colour: vec4<f32>,
    @location(1) reactive: vec4<f32>,
}

@fragment
fn fs_lighting(in: FsIn) -> LitOut {
    var out: LitOut;
    out.colour = lit_pixel(in);
    out.reactive = vec4<f32>(drop_mark);
    return out;
}

//@lamps-apart
struct LampsOut {
    @location(0) diffuse: vec4<f32>,
    @location(1) specular: vec4<f32>,
    @location(2) glow: vec4<f32>,
}

// What `lit_pixel` found of the lamps, for `fs_lamps`.
var<private> lamp_found: LampLight;

// The lamps' light alone, found before the lighting, which then reads it (`SPLIT_LAMPS`). Its
// module is made with `LAMPS_ONLY`, so the walk over the lamps runs in a small shader: in the
// whole lighting's an Adreno 750 takes some thirty times as long over it.
@fragment
fn fs_lamps(in: FsIn) -> LampsOut {
    lamp_found = LampLight(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    _ = lit_pixel(in);
    var out: LampsOut;
    let most = vec3<f32>(HDR_MOST);
    out.diffuse = vec4<f32>(min(lamp_found.diffuse * pre_exposure(), most), 0.0);
    out.specular = vec4<f32>(min(lamp_found.specular * pre_exposure(), most), 0.0);
    out.glow = vec4<f32>(min(lamp_found.glow, most), 0.0);
    return out;
}

// What the lamps' pass found at `px`.
fn lamps_read(px: vec2<i32>) -> LampLight {
    let scale = 1.0 / max(pre_exposure(), 1e-6);
    return LampLight(textureLoad(lamps_diffuse, px, 0).rgb * scale,
                     textureLoad(lamps_specular, px, 0).rgb * scale,
                     textureLoad(lamps_glow, px, 0).rgb);
}

//@end
struct MirrorOut {
    // Laid over the lit picture.
    @location(0) colour: vec4<f32>,
    // What it mirrors, kept for the next frame (`mirror_steady`).
    @location(1) kept: vec4<f32>,
}

// What smooth metal in a room, and a mirror anywhere, mirror of what stands round them, laid over
// the lit picture, where `fs_lighting` gave them the plain light round them: the frame, the traced
// world where the frame cannot show it, else (in a room) the probes' light that way. A pass of its
// own, so the lighting's every pixel does not carry its weight.
@fragment
fn fs_mirrors(in: FsIn) -> MirrorOut {
    var out: MirrorOut;
    out.colour = vec4<f32>(0.0);
    out.kept = vec4<f32>(0.0);
    let px = vec2<i32>(in.pos.xy);
    let d = textureLoad(g_depth, px, 0);
    let m = textureLoad(g_material, px, 0);
    // Nothing written where nothing mirrors: the history there is its cleared none.
    if (d <= 0.0 || m.g <= 0.5 || !has(F_PHYSICAL) || has(F_NO_MIRRORS)) {
        discard;
    }
    var bits = u32(m.a * 255.0 + 0.5);
    let record = materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL];
    let mirror = record.kind == KIND_MIRROR || record.kind == KIND_PLAIN_MIRROR;
    let indoor = (bits & G_INDOOR) != 0u;
    // A mirror keeps mirroring however rough, blurred by it.
    let mirroring = select(1.0 - smoothstep(METAL_MIRROR_ROUGH.x, METAL_MIRROR_ROUGH.y, m.r), 1.0, mirror);
    if ((record.flags & M_FACE) != 0u || mirroring <= 0.0 || !(indoor || mirror)
        || (bits & G_WATER) != 0u) {
        discard;
    }
    if (mirror) {
        bits |= G_MIRROR;
    }
    let surface = textureLoad(g_albedo, px, 0);
    var albedo = surface.rgb;
    if (record.kind == KIND_PLAIN_MIRROR) {
        albedo = vec3<f32>(luma(albedo));
    }
    let n = oct_decode(textureLoad(g_normal, px, 0).xy);
    let world = unproject(in.pos.xy, d);
    let dir = view_line(pixel_ndc(in.pos.xy));
    let v = -dir;
    var ao = 1.0;
    if (has(F_AO)) {
        ao = ambient_occlusion(in.pos.xy);
    }
    var bounce = vec4<f32>(0.0);
    if (has(F_GI)) {
        bounce = probe_light(world, n, (bits & G_INDOOR) != 0u);
    }
    // The ray spread by the roughness, the same way each frame so what it shows holds still.
    let r = reflect(dir, n);
    let a = 6.2831853 * ign(in.pos.xy);
    let b = ign(in.pos.xy + vec2<f32>(5.3, 1.7)) * 2.0 - 1.0;
    var rr = normalize(r + vec3<f32>(cos(a), sin(a), b) * mirror_spread(m.r, mirror));
    if (dot(rr, n) <= 0.0) {
        rr = r;
    }
    let seen = mirror_seen(world, n, rr, px, ign(in.pos.xy + vec2<f32>(11.0, 3.0)));
    let f0 = mix(vec3<f32>(0.04), albedo, m.g);
    let k = env_brdf(f0, m.r, max(dot(n, v), 0.0)) * ao * mirroring;
    var add = vec3<f32>(0.0);
    if (indoor) {
        let fill = frame.indoor_light.rgb;
        let ambient = mix(fill, room_kept(fill) + bounce.rgb, bounce.a);
        var room = ambient;
        if (has(F_GI)) {
            let lit = probe_light(world, rr, true);
            room = mix(room, room_kept(fill) + lit.rgb, lit.a);
        }
        // The room's surfaces that way, of which the light round them is only what lights them.
        room = mix(room * ROOM_REFLECTANCE, seen.colour, seen.trust);
        // The lamps' highlights `fs_lighting` laid on, held steady with what it mirrors.
        var spec = vec3<f32>(0.0);
        if (has(F_LAMPS)) {
//@lamps-apart
            if (SPLIT_LAMPS) {
                spec = lamps_read(px).specular;
            } else {
                spec = lamp_light(world, n, v, m.r, f0, bits, view_depth_at(world), in.pos.xy, true).specular;
            }
//@else
            spec = lamp_light(world, n, v, m.r, f0, bits, view_depth_at(world), in.pos.xy, true).specular;
//@end
            if ((bits & G_KEY_LAMP) != 0u) {
                spec *= surface.a;
            }
        }
        let shown = mirror_steady(world, k * room + spec * mirroring);
        add = shown - k * ambient - spec * mirroring;
    } else if (has(F_ATMOSPHERE) && seen.trust > 0.0) {
        // Outdoors: what stands near in place of the sky behind it.
        let up = smoothstep(-0.3, 0.5, r.z);
        let flat = calm_sky() * mix(0.35, 1.0, up);
        let sky_seen = sky_radiance(normalize(vec3<f32>(r.xy, max(r.z, 0.02))));
        let around = mix(frame.sky_light.rgb * mix(0.35, 1.0, up), bounce.rgb, bounce.a);
        let sky = around + (mix(flat, sky_seen, up) - flat) * (1.0 - bounce.a * 0.5);
        add = k * (seen.colour - sky) * seen.trust;
    }
    if (frame.umbrae[0].w > 0.0) {
        add *= umbra(world);
    }
    out.colour = vec4<f32>(add * pre_exposure(), 0.0);
    out.kept = mirror_kept;
    return out;
}

// How far before the eye retail's far plane cut the land off, metres.
const RETAIL_FAR_PLANE: f32 = 4000.0;

// Whether depth `d` at `pos` lies past retail's far plane, its own sky drawn behind the land.
fn past_retail(pos: vec2<f32>, d: f32) -> bool {
    return bitcast<u32>(frame.rain_ground.z) != 0u && d > 0.0
        && (frame.view * vec4<f32>(unproject(pos, d), 1.0)).z < -RETAIL_FAR_PLANE;
}

// Whether the ground can be wet: the pipeline for a dry day is made without the rain's work
// (`source::lighting_dry`).
const RAINS: bool = true;
//@lamps-apart
// Whether the lamps' light comes from their own pass (`source::split`), and whether this module is
// that pass's (`source::lamps`).
const SPLIT_LAMPS: bool = true;
const LAMPS_ONLY: bool = false;
// Which pixels that pass's module lights: 0 all, 1 those in rooms, 2 those outdoors. Each half
// alone is small enough to keep an Adreno's compiler from its slow way with a large shader.
const LAMPS_OF: u32 = 0u;
//@end

fn lit_pixel(in: FsIn) -> vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let d = textureLoad(g_depth, px, 0);
    let dir = view_line(pixel_ndc(in.pos.xy));
    if (d <= 0.0 || past_retail(in.pos.xy, d)) {
//@lamps-apart
        if (LAMPS_ONLY) {
            return vec4<f32>(0.0);
        }
//@end
        // Nothing drawn: the sky when the outside is seen, the dark of a dungeon when not.
        if (frame.switches.x == 0u) {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
        if (has(F_ATMOSPHERE)) {
            let below = view_line(pixel_ndc(in.pos.xy + vec2<f32>(0.0, 1.0)));
            let pixel = length(below - dir);
            var sky: vec3<f32>;
            if (air.cloud.x > 0.0) {
                let cl = cloud_cover(in.pos.xy);
                sky = ambience_sky(dir, heavens_behind(dir, pixel)) * (1.0 - clamp(cl.a, 0.0, 1.0))
                    + cl.rgb;
            } else {
                sky = ambience_sky(dir, heavens(dir, pixel));
            }
            return vec4<f32>(min(sky * pre_exposure(), vec3<f32>(HDR_MOST)), 1.0);
        }
        let backdrop = bitcast<u32>(frame.rain_ground.z);
        if (backdrop != 0u) {
            let c = textureSampleLevel(textures[backdrop - 1u], samp_clamp, in.pos.xy / frame.params.zw, 0.0);
            return vec4<f32>(c.rgb * pre_exposure(), 1.0);
        }
        return vec4<f32>(ambience_sky(dir, sky_colour(dir)) * pre_exposure(), 1.0);
    }
    let world = unproject(in.pos.xy, d);
    let surface = textureLoad(g_albedo, px, 0);
    var albedo = surface.rgb;
    var n = oct_decode(textureLoad(g_normal, px, 0).xy);
    var m = textureLoad(g_material, px, 0);
    var bits = u32(m.a * 255.0 + 0.5);
//@lamps-apart
    if (LAMPS_ONLY && LAMPS_OF == 1u) {
        if ((bits & G_INDOOR) == 0u) {
            discard;
        }
        bits |= G_INDOOR;
    }
    if (LAMPS_ONLY && LAMPS_OF == 2u) {
        if ((bits & G_INDOOR) != 0u) {
            discard;
        }
        bits &= ~G_INDOOR;
    }
    if (LAMPS_ONLY && LAMPS_OF != 1u && (bits & G_INDOOR) == 0u) {
        // Outdoors most pixels have no lamp near: nothing to find, whatever the surface.
        if (cluster_of(in.pos.xy, view_depth_at(world)).y == 0u) {
            return vec4<f32>(0.0);
        }
    }
//@end
    // The surface's own roughness, before the wet and the snow change it.
    let own_rough = m.r;
    // A face carries how much is skin in its metal channel (crate::face_detail).
    var skin = 0.0;
    var face = false;
    // Only a pixel with something in that channel, or as smooth as an eye, is looked up: most of
    // the world is neither.
    if ((m.g > 0.0 || m.r < 0.1) && (materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL].flags & M_FACE) != 0u) {
        skin = m.g;
        m.g = 0.0;
        face = true;
    }
    // A mirror spreads no light of its own; a plain one is colourless.
    if (m.g > 0.5 && !has(F_NO_MIRRORS)) {
        let kind = materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL].kind;
        if (kind == KIND_MIRROR || kind == KIND_PLAIN_MIRROR) {
            bits |= G_MIRROR;
            if (kind == KIND_PLAIN_MIRROR) {
                albedo = vec3<f32>(luma(albedo));
            }
        }
    }
    // Molten rock: its heat glowing whatever the light, the light on it a dark crust's. A glow
    // map's glow keeps its picture lit as it is.
    var molten = vec3<f32>(0.0);
    if ((bits & G_GLOWS) != 0u) {
        let glowing = materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL];
        if (glow_mapped(glowing)) {
            molten = glow_map_light(albedo, m.b * GLOW_MAP_MOST);
        } else if (eyes_lit(glowing)) {
            molten = eye_light(glowing, m.b, skin);
        } else {
            molten = molten_light(albedo, m.b);
            albedo *= MOLTEN_CRUST;
        }
        m.b = 0.0;
        bits &= ~G_GLOWS;
    }
    let v = -dir;
    let dist = distance(world, frame.camera.xyz);
    // How much of the surface stands in a puddle.
    var puddle = 0.0;
    // Wet where the water reaches: darker, and shining; under it, the water does the mirroring,
    // taking it over across the water's thin edge.
    var covered = 0.0;
    // How much of a film of rain smooths the surface, 0 to 1, and the film's own face: level where
    // the surface faces up, ringed by the drops landing on it near the eye, runnelled down a slope.
    var film = 0.0;
    var film_n = n;
    // How much of the light the drops' rings and splashes on it catch.
    var drops = 0.0;
    var mark = 0.0;
    // How snowy the land is, and what the prints in it keep of the sun.
    var snowy = 0.0;
    var print_sun = 1.0;
    if ((bits & G_INDOOR) == 0u) {
        snowy = land_snowy(world.xy);
        let wet = waterline_wet(world, pixel_foot(dist));
        albedo *= 1.0 - 0.45 * wet.x;
        m.r = mix(m.r, 0.18, wet.x);
        covered = wet.y;
        if (covered >= 1.0) {
            bits |= G_NO_MIRROR;
        }
        // The rain's, where no roof keeps it off: soaked darker and deeper in colour, hard ground
        // under a film that smooths it to a soft sheen, and puddles on the open ground whose
        // mirror the puddles' pass lays on.
        if (RAINS && (frame.jitter.z > 0.0 || frame.rain.w > 0.0)) {
            let ground = half_size(wet_ground, in.pos.xy);
            let open = ground.r;
            // Snow takes up the rain: no soak and no puddles on it; water takes none.
            let soak = rain_soak(n) * open * (1.0 - snowy);
            if (soak > 0.0 && (bits & G_WATER) == 0u) {
                var share: f32;
                if ((bits & G_TERRAIN) != 0u) {
                    share = land_wet_share(ground.a);
                } else {
                    share = KIND_WET[materials[textureLoad(g_ids, px, 0).r & ID_MATERIAL].kind];
                }
                let dark = soak * sqrt(share);
                // No sheen far off, where the film would only wash the hills grey.
                film = sqrt(soak) * share * (1.0 - smoothstep(WET_FAR.x, WET_FAR.y, dist));
                albedo = max(mix(vec3<f32>(luma(albedo)), albedo, 1.0 + 0.25 * dark), vec3<f32>(0.0))
                    * (1.0 - WET_DARKER * dark);
                // A roof or a wall sheds the rain: runnels down it while it rains, damp between,
                // and a roof, above the land, at most half the ground's sheen.
                var flat = smoothstep(0.6, 0.9, n.z);
                if ((bits & G_TERRAIN) == 0u && film > 0.0) {
                    var raised = 0.0;
                    if (has_land()) {
                        raised = smoothstep(1.0, 2.5, world.z - land_height(world.xy).x);
                    }
                    film *= 1.0 - WET_ROOF_LESS * raised;
                    flat = smoothstep(0.88, 0.97, n.z) * (1.0 - raised);
                    let run_part = (1.0 - flat) * smoothstep(-0.2, 0.0, n.z);
                    if (run_part > 0.0) {
                        let near = frame.rain.z * (1.0 - smoothstep(15.0, 30.0, dist));
                        var held = 0.25;
                        if (near > 0.0 && dot(n.xy, n.xy) > 1e-6) {
                            let run = film_runoff(world, n, pixel_foot(dist));
                            held = mix(held, run.y, near);
                            let down = normalize(n.xy);
                            film_n = normalize(n - vec3<f32>(-down.y, down.x, 0.0) * run.x * WET_RUN_BEND * near * run_part);
                            mark = max(mark, run.y * 0.6 * near * run_part);
                        }
                        film *= mix(1.0, mix(WET_RUN_DRY, 1.0, held), run_part);
                    }
                }
                m.r = mix(m.r, min(m.r, WET_FILM_ROUGH), film);
                let level = film * flat;
                if (level > 0.0) {
                    film_n = normalize(mix(film_n, vec3<f32>(0.0, 0.0, 1.0), level * 0.8));
                    // Stirred while it rains, near enough to see it.
                    let stir = level * frame.rain.z * (1.0 - smoothstep(30.0, 60.0, dist));
                    if (stir > 0.0) {
                        film_n = normalize(film_n - vec3<f32>(film_stir(world.xy) * WET_STIR * stir, 0.0));
                    }
                    // Only while it rains, and near enough to see.
                    let near = level * frame.rain.z * (1.0 - smoothstep(8.0, 22.0, dist));
                    if (near > 0.0) {
                        let dr = film_drops(world.xy, pixel_foot(dist));
                        film_n = normalize(film_n - vec3<f32>(dr.xy * WET_DROP_BEND * near, 0.0));
                        drops = dr.z * near;
                        mark = min(drops * 2.0, 0.8);
                    }
                }
            }
            // Drops splashing on the open ground near the eye.
            if (open > 0.0 && frame.rain.z > 0.0 && dist < 16.0 && n.z > 0.3) {
                drops += rain_splashes(world.xy, pixel_foot(dist)) * smoothstep(0.3, 0.85, n.z)
                    * (1.0 - smoothstep(7.0, 16.0, dist)) * open * frame.rain.z * SPLASH_LIGHT;
            }
            if ((bits & G_TERRAIN) != 0u && wet.x < 0.01 && open > 0.0) {
                let pd = ground.gb * smoothstep(0.82, 0.95, n.z) * open * (1.0 - snowy);
                puddle = pd.x;
                // The ground under the water darker, the damp round it a little.
                albedo *= (1.0 - 0.2 * pd.y) * (1.0 - 0.5 * puddle);
                m.r = mix(m.r, 0.06, puddle);
                m.g = m.g * (1.0 - puddle);
                if (puddle > 0.0) {
                    n = normalize(mix(n, puddle_normal(world.xy, puddle_rings(dist)), puddle));
                }
            }
        }
    }
    // What the light below asks of the rain, held in two words: more values carried through all of it
    // slow every pixel, wet or not.
    var rain_held = 0u;
    var film_held = 0u;
    if (RAINS) {
        rain_held = pack4x8unorm(vec4<f32>(film, drops / DROPS_MOST, mark, puddle));
        film_held = pack2x16snorm(oct_encode(film_n));
    }
    // Fresh snow over the open snowy ground and the flatter tops of what stands still on it,
    // the snow lying on those tops snowing or not, and the prints trodden into the ground.
    if (snowy > 0.0 && (bits & (G_WATER | G_MOVES)) == 0u) {
        let cover = frame.snow.y * snowy;
        var lie = 0.0;
        if ((bits & G_TERRAIN) == 0u) {
            lie = frame.rain_ground.y * snowy;
        }
        if (cover > 0.0 || lie > 0.0) {
            var sky_open = 1.0;
            if (frame.rain.x > 0.0) {
                sky_open = 1.0 - shelter_share(world + vec3<f32>(n.xy * 0.35, 0.0), 0.4);
            }
            var lay: f32;
            if ((bits & G_TERRAIN) != 0u) {
                lay = cover * smoothstep(0.45, 0.8, n.z) * 0.65;
            } else {
                // Its edge on a slope wanders.
                let wobble = land_noise(world.xy + world.zz * 0.7, 0.45) - 0.5;
                lay = cover * smoothstep(0.6 + 0.2 * wobble, 0.85 + 0.1 * wobble, n.z) * 0.9;
                lay = max(lay, lie * smoothstep(LIE_SHED.x + 0.12 * wobble, LIE_SHED.y + 0.08 * wobble, n.z) * LIE_MOST);
            }
            let k = lay * sky_open;
            let fresh = FRESH_SNOW * (0.94 + 0.06 * land_noise(world.xy, 0.37));
            albedo = mix(albedo, fresh, k);
            m.r = mix(m.r, 0.6, k);
            m.g = m.g * (1.0 - k);
        }
        if ((bits & G_TERRAIN) != 0u && dist < frame.trail.z * 1.5) {
            let t = trail_at(world.xy);
            // Soft snow takes them, and ice under fresh snow.
            let soft = land_typed(world.xy, bitcast<u32>(frame.trail.w));
            let k = max(soft, frame.snow.y) * snowy;
            n = normalize(n - vec3<f32>(t.xy * k, 0.0) * n.z);
            // The floor of a print sees less of the sky: grey-blue in its shade.
            albedo *= mix(vec3<f32>(1.0), vec3<f32>(0.8, 0.84, 0.92), t.z * k);
            print_sun = mix(1.0, t.w, k);
        }
    }
    let depth = view_depth_at(world);
    var sun_vis = print_sun;
    // A face turned from the sun takes none of it, but for leaves, skin and snow.
    let sun_least = select(0.0, -0.2, (bits & G_FOLIAGE) != 0u || skin > 0.0 || snowy > 0.0);
//@lamps-apart
    if (!LAMPS_ONLY && has(F_SHADOWS) && (bits & G_INDOOR) == 0u && dot(n, frame.sun_dir.xyz) > sun_least) {
//@else
    if (has(F_SHADOWS) && (bits & G_INDOOR) == 0u && dot(n, frame.sun_dir.xyz) > sun_least) {
//@end
        sun_vis *= sun_shadow(world, n, depth, in.pos.xy);
        if (sun_vis > 0.0) {
            sun_vis *= contact_shadow(world, n, depth, in.pos.xy);
        }
    }
    // The clouds' shadows drift over the land.
//@lamps-apart
    if (!LAMPS_ONLY && (bits & G_INDOOR) == 0u && sun_vis > 0.0) {
//@else
    if ((bits & G_INDOOR) == 0u && sun_vis > 0.0) {
//@end
        sun_vis *= cloud_shadow(world);
    }
    var lamp = LampLight(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
//@lamps-apart
    if (SPLIT_LAMPS && has(F_LAMPS)) {
        lamp = lamps_read(px);
    } else if (has(F_LAMPS)) {
//@else
    if (has(F_LAMPS)) {
//@end
        // A film of rain mirrors the lamps more sharply than the sun or the sky.
        var lamp_rough = m.r;
        // The mirrored lamps are the night's: by day they fade as the lamps' glow does.
        if (RAINS && (rain_held & 0xFFu) != 0u) {
            let film = unpack4x8unorm(rain_held).x;
            lamp_rough = min(m.r, mix(m.r, WET_LAMP_ROUGH, film));
            lamp_wet = film * lamp_day_share();
            lamp_film_n = oct_decode(unpack2x16snorm(film_held));
        }
//#if natural-edges
        let arc = (textureLoad(g_ids, vec2<i32>(in.pos.xy), 0).r >> ID_ARC) & ID_ARC_HELD;
        if (arc != 0u) {
            set_lamp_arc(arc_faces(arc), n);
        }
//#end
        lamp = lamp_light(world, n, v, lamp_rough, mix(vec3<f32>(0.04), albedo, m.g), bits, depth, in.pos.xy, true);
    } else if ((bits & G_INDOOR) != 0u && has(F_PHYSICAL)) {
        lamp.diffuse = max(room_floor(vec3<f32>(0.0), vec3<f32>(0.0)), vec3<f32>(0.0));
    }
//@lamps-apart
    if (LAMPS_ONLY) {
        lamp_found = lamp;
        return vec4<f32>(0.0);
    }
//@end
    // What a surface's relief keeps from its key light: the lamps', or the sun's.
    if ((bits & G_KEY_LAMP) != 0u) {
        lamp.diffuse *= surface.a;
        lamp.specular *= surface.a;
    } else {
        sun_vis *= surface.a;
    }
    var ao = 1.0;
    if (has(F_AO)) {
        ao = ambient_occlusion(in.pos.xy);
    }
    // Past the shadow distance the sun keeps the occlusion's darkening, not the full sun, and the
    // hills' shadows from the far field's heights.
    if (has(F_SHADOWS) && (bits & G_INDOOR) == 0u) {
        sun_vis *= mix(ao, 1.0, shadow_reach(depth));
        let last = frame.cascade_far.w;
        let hills = smoothstep(last * 0.5, last * 0.9, depth);
        if (hills > 0.0 && sun_vis > 0.0) {
            sun_vis *= mix(1.0, far_hill_shadow(world), hills);
        }
    }
    var bounce = vec4<f32>(0.0);
    if (has(F_GI)) {
        bounce = probe_light(world, n, (bits & G_INDOOR) != 0u);
    }
    var c = shade_lit(albedo, n, v, m.r, m.g, m.b, bits, sun_vis, ao, lamp.diffuse, bounce)
        + lamp.specular + albedo * lamp.glow * (LAMP_GLOW / max(pre_exposure(), 1e-6)) + molten;
    // Metal and anything as smooth as standing water mirror the sky itself, its gradient and its
    // sun side, where the rest take one colour.
    if ((m.g > 0.5 || m.r < 0.1) && has(F_ATMOSPHERE) && (bits & (G_INDOOR | G_NO_MIRROR | G_WATER | G_TERRAIN)) == 0u) {
        let r = reflect(dir, n);
        let up = smoothstep(-0.3, 0.5, r.z);
        let flat = calm_sky() * mix(0.35, 1.0, up);
        let seen = sky_radiance(normalize(vec3<f32>(r.xy, max(r.z, 0.02))));
        let f0 = mix(vec3<f32>(0.04), albedo, m.g);
        let k = env_brdf(f0, m.r, max(dot(n, v), 0.0)) * ao;
        c += k * (mix(flat, seen, up) - flat) * (1.0 - bounce.a * 0.5);
    }
    // Smooth ground (ice) shows a soft sheen of the sky, mostly at a glance; smooth room walls a
    // soft sheen of the room's light, and of the probes' where they are trusted.
    // A film of rain shows a fainter one.
    var filmed = 0.0;
    var face_n = n;
    if (RAINS && (rain_held & 0xFFu) != 0u) {
        filmed = unpack4x8unorm(rain_held).x;
        face_n = oct_decode(unpack2x16snorm(film_held));
    }
    let sheen = sheen_of(own_rough) * sheen_of(m.r) + filmed * WET_SHEEN;
    if (sheen > 0.0 && m.g <= 0.5 && has(F_PHYSICAL) && (bits & (G_NO_MIRROR | G_WATER)) == 0u) {
        let r = reflect(dir, face_n);
        let k = env_brdf(vec3<f32>(0.04), m.r, max(dot(face_n, v), 0.0)) * sheen * ao;
        if ((bits & G_INDOOR) != 0u) {
            // The ray spread by the roughness, a new way each frame for the smoothing to blend.
            let turn = frame.wind.w * 7.31;
            let a = 6.2831853 * fract(ign(in.pos.xy) + turn);
            let b = fract(ign(in.pos.xy + vec2<f32>(5.3, 1.7)) + turn) * 2.0 - 1.0;
            var rr = normalize(r + vec3<f32>(cos(a), sin(a), b) * m.r * 0.4);
            if (dot(rr, n) <= 0.0) {
                rr = r;
            }
            let fill = room_own(frame.indoor_light.rgb);
            let ambient = mix(fill, fill * 0.5 + bounce.rgb, bounce.a);
            var room = ambient;
            if (has(F_GI)) {
                let seen = probe_light(world, rr, true);
                room = mix(room, fill * 0.5 + seen.rgb, seen.a);
            }
            let hit = room_mirror(world + n * 0.02, rr, ambient, fract(ign(in.pos.xy + vec2<f32>(11.0, 3.0)) + turn));
            room = mix(room, hit.rgb, hit.a);
            // In place of the plain room light `shade_lit` mirrored.
            c += k * (room * ROOM_SHEEN - ambient);
        } else if (((bits & G_TERRAIN) != 0u || filmed > 0.0) && has(F_ATMOSPHERE)) {
            let up = smoothstep(-0.3, 0.5, r.z);
            let flat = calm_sky() * mix(0.35, 1.0, up);
            let seen = sky_radiance(normalize(vec3<f32>(r.xy, max(r.z, 0.05))));
            c += k * (seen - flat) * (1.0 - bounce.a * 0.5);
        }
    }
    // Light through skin: the sun reaches a little past the shadow edge, reddened.
    if (skin > 0.0 && has(F_PHYSICAL) && (bits & G_INDOOR) == 0u) {
        let ndl = dot(n, frame.sun_dir.xyz);
        let wrap = max((ndl + SKIN_WRAP) / (1.0 + SKIN_WRAP), 0.0) - max(ndl, 0.0);
        c += albedo * SKIN_THROUGH * frame.sun_light.rgb * wrap * skin * max(sun_vis, 0.35 * ao);
    }
    // Wet eyes: a round, wet surface shows the bright sky above as a small catchlight.
    if (face && m.r < 0.08 && (bits & G_INDOOR) == 0u) {
        let r = reflect(-v, n);
        let window = normalize(vec3<f32>(0.0, 0.0, 0.2) + v);
        let catch_light = pow(max(dot(r, window), 0.0), EYE_CATCH_SHARP);
        c += frame.sky_light.rgb * catch_light * EYE_CATCH * ao;
    }
    if (covered > 0.0 && covered < 1.0) {
        let under = shade_lit(albedo, n, v, m.r, m.g, m.b, bits | G_NO_MIRROR, sun_vis, ao,
                              lamp.diffuse, bounce) + lamp.specular;
        c = mix(c, under, covered);
    }
    // Snow crystals glinting in the sun near the eye: on soft snow, and on ice under fresh snow.
    if (snowy > 0.0 && (bits & G_TERRAIN) != 0u && dist < 25.0 && sun_vis > 0.0 && frame.sun_dir.z > 0.0) {
        let foot = dist * 2.0 * frame.cluster_z.w / frame.params.w;
        let crystals = min(snowy, max(land_typed(world.xy, bitcast<u32>(frame.trail.w)), frame.snow.y));
        let g = snow_glint(world.xy, v, foot) * crystals * (1.0 - smoothstep(12.0, 25.0, dist));
        c += frame.sun_light.rgb * g * sun_vis * 4.0;
    }
    // The drops' rings and splashes catch the overcast's light, and a lamp's near by.
    if (RAINS && (rain_held & 0xFF00u) != 0u) {
        var air_light = frame.fog.rgb;
        if (has(F_PHYSICAL)) {
            air_light = frame.sky_light.rgb;
        }
        c += (air_light + lamp.diffuse) * unpack4x8unorm(rain_held).y * DROPS_MOST * WET_DROP_LIGHT * 0.25;
    }
    if (frame.umbrae[0].w > 0.0) {
        c *= umbra(world);
    }
    if ((bits & G_INDOOR) == 0u) {
        if (has(F_ATMOSPHERE)) {
            c = aerial(c, world, dir);
        } else {
            // Retail fogged by the whole distance.
            let whole = bitcast<u32>(frame.rain_ground.z) != 0u;
            let far = select(distance(world.xy, frame.camera.xy), distance(world, frame.camera.xyz), whole);
            c = mix(c, sky_colour(dir), fog_amount(far));
        }
    }
    drop_mark = unpack4x8unorm(rain_held).z;
    // Alpha: one, and over it how much of the pixel is puddle, which the puddles' pass reads.
    return vec4<f32>(min(c * pre_exposure(), vec3<f32>(HDR_MOST)), 1.0 + unpack4x8unorm(rain_held).w);
}
