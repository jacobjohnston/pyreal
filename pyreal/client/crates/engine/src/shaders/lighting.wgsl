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

// A face's skin: how far the sun's light reaches round past its shadow edge, and its colour there
// (light that has passed through skin comes out red).
const SKIN_WRAP: f32 = 0.35;
const SKIN_THROUGH: vec3<f32> = vec3<f32>(0.75, 0.32, 0.22);
// An eye's catchlight: how bright, and how small (higher is smaller).
const EYE_CATCH: f32 = 6.0;
const EYE_CATCH_SHARP: f32 = 120.0;
// What stands over the ground round the eye (rain.wgsl).
@group(3) @binding(10) var shelter_map: texture_depth_2d;
// The prints trodden into the snow round the eye (snow.rs): the dent and the heap round it.
@group(3) @binding(14) var trail_map: texture_2d<f32>;

// The roughness ice's sheen fades in over and out over: smoother is a glaze, a mirror or water,
// rougher is stone.
const SHEEN_ROUGH: vec4<f32> = vec4<f32>(0.18, 0.24, 0.34, 0.42);
// How strongly smooth room walls mirror the room, over a plain surface's Fresnel.
const ROOM_SHEEN: f32 = 6.0;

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
// from it meets their base, none past the map's reach.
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
    return 1.0 - m.w * edge * (1.0 - through);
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

fn lit_pixel(in: FsIn) -> vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let d = textureLoad(g_depth, px, 0);
    let dir = view_line(pixel_ndc(in.pos.xy));
    if (d <= 0.0) {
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
                    + cl.rgb * frame.ambience_clouds.rgb;
            } else {
                sky = ambience_sky(dir, heavens(dir, pixel));
            }
            return vec4<f32>(min(sky * pre_exposure(), vec3<f32>(HDR_MOST)), 1.0);
        }
        return vec4<f32>(ambience_sky(dir, sky_colour(dir)) * pre_exposure(), 1.0);
    }
    let world = unproject(in.pos.xy, d);
    let surface = textureLoad(g_albedo, px, 0);
    var albedo = surface.rgb;
    var n = oct_decode(textureLoad(g_normal, px, 0).xy);
    var m = textureLoad(g_material, px, 0);
    var bits = u32(m.a * 255.0 + 0.5);
    // The surface's own roughness, before the wet and the snow change it.
    let own_rough = m.r;
    // A face carries how much is skin in its metal channel (crate::face_detail).
    var skin = 0.0;
    var face = false;
    // Only a pixel with something in that channel, or as smooth as an eye, is looked up: most of
    // the world is neither.
    if ((m.g > 0.0 || m.r < 0.1) && (materials[textureLoad(g_ids, px, 0).r & ~ID_GROWTH].flags & M_FACE) != 0u) {
        skin = m.g;
        m.g = 0.0;
        face = true;
    }
    // Molten rock: its heat glowing whatever the light, the light on it a dark crust's.
    var molten = vec3<f32>(0.0);
    if ((bits & G_GLOWS) != 0u) {
        molten = molten_light(albedo, m.b);
        albedo *= MOLTEN_CRUST;
        m.b = 0.0;
        bits &= ~G_GLOWS;
    }
    let v = -dir;
    let dist = distance(world, frame.camera.xyz);
    // How open the surface is to the rain, and how much of it stands in a puddle.
    var open = 0.0;
    var puddle = 0.0;
    // Wet where the water reaches: darker, and shining; under it, the water does the mirroring,
    // taking it over across the water's thin edge.
    var covered = 0.0;
    // How much of a film of rain smooths the surface, 0 to 1, and the film's own face: level where
    // the surface faces up, ringed by the drops landing on it near the eye, runnelled down a slope.
    var film = 0.0;
    var film_n = n;
    // How much of the light the drops' rings on it catch.
    var drops = 0.0;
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
        if (frame.jitter.z > 0.0 || frame.rain.w > 0.0) {
            // A wall is read a step out from its face, clear of its own top.
            open = 1.0 - shelter_share(world + vec3<f32>(n.xy * 0.35, 0.0), 0.4);
            // Snow takes up the rain: no soak and no puddles on it; water takes none.
            let soak = rain_soak(n) * open * (1.0 - snowy);
            if (soak > 0.0 && (bits & G_WATER) == 0u) {
                var share: f32;
                if ((bits & G_TERRAIN) != 0u) {
                    share = land_wet_share(world.xy);
                } else {
                    share = KIND_WET[materials[textureLoad(g_ids, px, 0).r & ~ID_GROWTH].kind];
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
                            drop_mark = max(drop_mark, run.y * 0.6 * near * run_part);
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
                        drop_mark = min(drops * 2.0, 0.8);
                    }
                }
            }
            if ((bits & G_TERRAIN) != 0u && wet.x < 0.01 && open > 0.0) {
                let pd = puddle_at(world, n) * open * (1.0 - snowy);
                puddle = pd.x;
                // The ground under the water darker, the damp round it a little.
                albedo *= (1.0 - 0.2 * pd.y) * (1.0 - 0.5 * puddle);
                m.r = mix(m.r, 0.06, puddle);
                m.g = m.g * (1.0 - puddle);
                n = normalize(mix(n, puddle_normal(world.xy, puddle_rings(dist)), puddle));
            }
        }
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
    if (has(F_SHADOWS) && (bits & G_INDOOR) == 0u && dot(n, frame.sun_dir.xyz) > -0.2) {
        sun_vis *= sun_shadow(world, n, depth, in.pos.xy) * contact_shadow(world, n, depth, in.pos.xy);
    }
    // The clouds' shadows drift over the land.
    if ((bits & G_INDOOR) == 0u && sun_vis > 0.0) {
        sun_vis *= cloud_shadow(world);
    }
    var lamp = LampLight(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    if (has(F_LAMPS)) {
        // A film of rain mirrors the lamps more sharply than the sun or the sky.
        let lamp_rough = min(m.r, mix(m.r, WET_LAMP_ROUGH, film));
        // The mirrored lamps are the night's: by day they fade as the lamps' glow does.
        if (film > 0.0) {
            lamp_wet = film * lamp_day_share();
            lamp_film_n = film_n;
        }
        lamp = lamp_light(world, n, v, lamp_rough, mix(vec3<f32>(0.04), albedo, m.g), bits, depth, in.pos.xy, true);
    } else if ((bits & G_INDOOR) != 0u && has(F_PHYSICAL)) {
        lamp.diffuse = max(room_floor(vec3<f32>(0.0), vec3<f32>(0.0)), vec3<f32>(0.0));
    }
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
        bounce = probe_light(world, n);
    }
    var c = shade_lit(albedo, n, v, m.r, m.g, m.b, bits, sun_vis, ao, lamp.diffuse, bounce)
        + lamp.specular + albedo * lamp.glow * (LAMP_GLOW / max(pre_exposure(), 1e-6)) + molten;
    // Metal and anything as smooth as standing water mirror the sky itself, its gradient and its
    // sun side, where the rest take one colour.
    if ((m.g > 0.5 || m.r < 0.1) && has(F_ATMOSPHERE) && (bits & (G_INDOOR | G_NO_MIRROR | G_WATER | G_TERRAIN)) == 0u) {
        let r = reflect(dir, n);
        let up = smoothstep(-0.3, 0.5, r.z);
        let flat = frame.sky_light.rgb * mix(0.35, 1.0, up);
        let seen = sky_radiance(normalize(vec3<f32>(r.xy, max(r.z, 0.02))));
        let f0 = mix(vec3<f32>(0.04), albedo, m.g);
        c += env_brdf(f0, m.r, max(dot(n, v), 0.0)) * (mix(flat, seen, up) - flat) * ao
            * (1.0 - bounce.a * 0.5);
    }
    // Smooth ground (ice) shows a soft sheen of the sky, mostly at a glance; smooth room walls a
    // soft sheen of the room's light, and of the probes' where they are trusted.
    // A film of rain shows a fainter one.
    let sheen = sheen_of(own_rough) * sheen_of(m.r) + film * WET_SHEEN;
    if (sheen > 0.0 && m.g <= 0.5 && has(F_PHYSICAL) && (bits & (G_NO_MIRROR | G_WATER)) == 0u) {
        let r = reflect(dir, film_n);
        let k = env_brdf(vec3<f32>(0.04), m.r, max(dot(film_n, v), 0.0)) * sheen * ao;
        if ((bits & G_INDOOR) != 0u) {
            // The ray spread by the roughness, a new way each frame for the smoothing to blend.
            let turn = frame.wind.w * 7.31;
            let a = 6.2831853 * fract(ign(in.pos.xy) + turn);
            let b = fract(ign(in.pos.xy + vec2<f32>(5.3, 1.7)) + turn) * 2.0 - 1.0;
            var rr = normalize(r + vec3<f32>(cos(a), sin(a), b) * m.r * 0.4);
            if (dot(rr, n) <= 0.0) {
                rr = r;
            }
            let fill = frame.indoor_light.rgb;
            let ambient = mix(fill, fill * 0.5 + bounce.rgb, bounce.a);
            var room = ambient;
            if (has(F_GI)) {
                let seen = probe_light(world, rr);
                room = mix(room, fill * 0.5 + seen.rgb, seen.a);
            }
            let hit = room_mirror(world + n * 0.02, rr, ambient, fract(ign(in.pos.xy + vec2<f32>(11.0, 3.0)) + turn));
            room = mix(room, hit.rgb, hit.a);
            // In place of the plain room light `shade_lit` mirrored.
            c += k * (room * ROOM_SHEEN - ambient);
        } else if (((bits & G_TERRAIN) != 0u || film > 0.0) && has(F_ATMOSPHERE)) {
            let up = smoothstep(-0.3, 0.5, r.z);
            let flat = frame.sky_light.rgb * mix(0.35, 1.0, up);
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
    // The drops' rings on a film of rain catch the overcast's light, and a lamp's near by.
    if (drops > 0.0) {
        var air_light = frame.fog.rgb;
        if (has(F_PHYSICAL)) {
            air_light = frame.sky_light.rgb;
        }
        c += (air_light + lamp.diffuse) * drops * WET_DROP_LIGHT * 0.25;
    }
    // Drops splashing on the open ground near the eye, lit by the overcast.
    if (open > 0.0 && frame.rain.z > 0.0 && dist < 16.0 && n.z > 0.3) {
        let footprint = dist * 2.0 * frame.cluster_z.w / frame.params.w;
        let s = rain_splashes(world.xy, footprint) * smoothstep(0.3, 0.85, n.z)
            * (1.0 - smoothstep(7.0, 16.0, dist)) * open * frame.rain.z;
        var air_light = frame.fog.rgb;
        if (has(F_PHYSICAL)) {
            air_light = frame.sky_light.rgb;
        }
        c += air_light * s * 0.6;
    }
    if (frame.umbrae[0].w > 0.0) {
        c *= umbra(world);
    }
    if ((bits & G_INDOOR) == 0u) {
        if (has(F_ATMOSPHERE)) {
            c = aerial(c, world, dir);
        } else {
            c = mix(c, sky_colour(dir), fog_amount(distance(world.xy, frame.camera.xy)));
        }
    }
    // Alpha: one, and over it how much of the pixel is puddle, which the puddles' pass reads.
    return vec4<f32>(min(c * pre_exposure(), vec3<f32>(HDR_MOST)), 1.0 + puddle);
}
