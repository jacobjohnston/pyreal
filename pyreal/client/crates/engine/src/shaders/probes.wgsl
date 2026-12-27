// The probes' update: a workgroup per probe, a ray per invocation over a Fibonacci sphere turned
// at random each trace.
// A ray that hits a surface takes its picture's colour (the hit triangle's texture coordinates
// read from the shared pools) lit by the sun (a shadow ray), the frame's nearest lamps and the
// probes' own light from last time (so light bounces again and again over the frames); a ray that
// escapes takes the sky's light, none in a dungeon. A probe whose rays mostly meet backs of
// surfaces is buried in a wall or the ground and is not trusted.

@group(1) @binding(0) var world_rays: acceleration_structure;
@group(1) @binding(1) var<storage, read_write> probes: array<Probe>;
@group(1) @binding(2) var<storage, read> vertex_words: array<u32>;
@group(1) @binding(3) var<storage, read> index_words: array<u32>;
// Per instance of the top level, where its mesh's draws start in `geoms` (`RAY_ROOM`: it stands
// in a room).
@group(1) @binding(4) var<storage, read> ray_instances: array<u32>;
// Per draw: its first index and its material.
@group(1) @binding(5) var<storage, read> geoms: array<vec2<u32>>;
@group(1) @binding(6) var<uniform> grid: ProbeGrid;
@group(1) @binding(7) var<storage, read> lamps: array<Lamp>;

const RAYS: u32 = 32u;
const RAY_ROOM: u32 = 0x80000000u;
// The probes round the eye traced every frame: across, along, up.
const NEAR: vec4<u32> = vec4<u32>(12u, 12u, 4u, 0u);
const REACH: f32 = 80.0;
// A ray brings at most this many times the trace's mean light, so one ray meeting a lamp's hot
// spot does not light the probe for a second.
const FIREFLY: f32 = 6.0;
// The share of rays meeting backs over which a probe goes from trusted to buried.
const BURIED: vec2<f32> = vec2<f32>(0.15, 0.35);
// A pool vertex's words: position (3), normal, texture coordinates (2), two more.
const VERTEX_WORDS: u32 = 8u;

var<workgroup> sums: array<vec4<f32>, 128>;
var<workgroup> mean_light: array<f32, 32>;

fn vertex_position(i: u32) -> vec3<f32> {
    let w = i * VERTEX_WORDS;
    return vec3<f32>(bitcast<f32>(vertex_words[w]), bitcast<f32>(vertex_words[w + 1u]),
                     bitcast<f32>(vertex_words[w + 2u]));
}

fn vertex_uv(i: u32) -> vec2<f32> {
    let w = i * VERTEX_WORDS + 4u;
    return vec2<f32>(bitcast<f32>(vertex_words[w]), bitcast<f32>(vertex_words[w + 1u]));
}

fn mix_bits(x: u32) -> u32 {
    var h = x;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return h;
}

// A uniformly random turn for `seed` (Shoemake's), as a quaternion.
fn random_turn(seed: u32) -> vec4<f32> {
    let a = mix_bits(seed);
    let b = mix_bits(a);
    let c = mix_bits(b);
    let u = vec3<f32>(f32(a >> 8u), f32(b >> 8u), f32(c >> 8u)) / 16777216.0;
    let s1 = sqrt(1.0 - u.x);
    let s2 = sqrt(u.x);
    let t1 = 2.0 * PI * u.y;
    let t2 = 2.0 * PI * u.z;
    return vec4<f32>(s1 * sin(t1), s1 * cos(t1), s2 * sin(t2), s2 * cos(t2));
}

fn turned(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn probe_position(cell: vec3<i32>) -> vec3<f32> {
    return vec3<f32>(cell) * grid.spacing.xyz;
}

// The grid's first frame (the probes started again, or the time of day set): last time's light
// is forgotten.
fn afresh() -> bool {
    return (grid.dims.w >> 8u) == 0u;
}

// The probes' light at `p` on a surface facing `n`, last time's (zero where untrusted, and on a
// room's surface where the probe stands outside).
fn bounce_at(p: vec3<f32>, n: vec3<f32>, indoor: bool) -> vec3<f32> {
    let cell = vec3<i32>(round(p / grid.spacing.xyz));
    let rel = cell - grid.base.xyz;
    if (afresh() || any(rel < vec3<i32>(0)) || any(rel >= vec3<i32>(grid.dims.xyz))) {
        return vec3<f32>(0.0);
    }
    let pr = probes[probe_slot(cell, grid.dims.xyz)];
    if (pr.state.w <= 0.0 || any(vec3<i32>(pr.state.xyz) != cell)) {
        return vec3<f32>(0.0);
    }
    return probe_eval(pr.r, pr.g, pr.b, probe_lobe(n)) * pr.state.w * select(1.0, probe_inside(pr.life), indoor);
}

// The light leaving a surface the ray met, its picture read at mip `level` and lit over `fill`:
// (radiance times pi, 1 for its back).
fn hit_light(dir: vec3<f32>, hit: RayIntersection, level: f32, fill: vec3<f32>) -> vec4<f32> {
    let place = ray_instances[hit.instance_index];
    let g = geoms[(place & ~RAY_ROOM) + hit.geometry_index];
    let first = g.x + hit.primitive_index * 3u;
    let i0 = index_words[first];
    let i1 = index_words[first + 1u];
    let i2 = index_words[first + 2u];
    let b = vec3<f32>(1.0 - hit.barycentrics.x - hit.barycentrics.y, hit.barycentrics);
    let uv = vertex_uv(i0) * b.x + vertex_uv(i1) * b.y + vertex_uv(i2) * b.z;
    let p0 = vertex_position(i0);
    let local_n = cross(vertex_position(i1) - p0, vertex_position(i2) - p0);
    var n = normalize((hit.object_to_world * vec4<f32>(local_n, 0.0)).xyz);
    let back = dot(n, dir) > 0.0;
    if (back) {
        n = -n;
    }
    let m = materials[g.y];
    var albedo = m.base_color.rgb;
    if ((m.flags & M_TERRAIN) != 0u) {
        albedo = vec3<f32>(0.22, 0.24, 0.15);
    } else if ((m.flags & M_HAS_BASE) != 0u) {
        albedo *= textureSampleLevel(textures[m.tex_base], samp_repeat, uv, level).rgb;
    }
    let at = (hit.object_to_world * vec4<f32>(p0 * b.x + vertex_position(i1) * b.y
        + vertex_position(i2) * b.z, 1.0)).xyz;
    var e = bounce_at(at + n * 0.3, n, (place & RAY_ROOM) != 0u) + fill;
    var sq: ray_query;
    // The sun, where the eye's place sees the sky, through a shadow ray.
    if (grid.sun.w > 0.0) {
        let ndl = dot(n, frame.sun_dir.xyz);
        if (ndl > 0.0) {
            rayQueryInitialize(&sq, world_rays,
                               RayDesc(0x5u, 0xFFu, 0.02, 300.0, at + n * 0.05, frame.sun_dir.xyz));
            rayQueryProceed(&sq);
            if (rayQueryGetCommittedIntersection(&sq).kind == RAY_QUERY_INTERSECTION_NONE) {
                e += grid.sun.rgb * ndl;
            }
        }
    }
    // The lamps nearest the eye, wherever it looks, unshadowed; outdoors held under the sky's.
    var outdoors = vec3<f32>(0.0);
    let count = u32(max(grid.base.w, 0));
    for (var k = 0u; k < count; k++) {
        let l = lamps[k];
        let to = lamp_at(l, at) - at;
        let d2 = max(dot(to, to), 0.25);
        let d = sqrt(d2);
        if (d < l.range) {
            let facing = max(dot(n, to / d), 0.0);
            if ((l.flags & 256u) == 0u && has(F_PHYSICAL)) {
                // Outdoors, the same light the lamp throws directly.
                outdoors += outdoor_lamp(l, d) * outdoor_lamp_scale() * facing * lamp_copies(l) * hour_share(l);
            } else {
                // A room's lamp as it lights the room directly, held to its colour.
                e += room_lamp(l, dot(to, to)) * facing * lamp_copies(l);
            }
        }
    }
    e += lamps_held(outdoors, e);
    var glow = vec3<f32>(0.0);
    if ((m.flags & M_LUMINOUS) != 0u) {
        glow = albedo * m.emissive.x * EMISSIVE_UNITS;
    }
    return vec4<f32>(albedo * e + glow, select(0.0, 1.0, back));
}

// The light a ray that escapes brings: the sky's, as the dats' ambient spreads it over the
// upper half, so an open level surface takes exactly the sky's light; none in a dungeon.
fn miss_light(dir: vec3<f32>) -> vec3<f32> {
    if (grid.sun.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    return frame.sky_light.rgb * smoothstep(-0.05, 0.1, dir.z);
}

@compute @workgroup_size(32)
fn update(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let total = grid.dims.x * grid.dims.y * grid.dims.z;
    // Each frame traces a share of the probes: every probe once in `dims.w`'s low byte frames.
    let share = max(grid.dims.w & 0xFFu, 1u);
    let d = vec3<i32>(grid.dims.xyz);
    // The probes round the eye, every frame, after the share.
    let near_first = grid.base.xyz + d / 2 - vec3<i32>(NEAR.xyz) / 2;
    let in_share = (total + share - 1u) / share;
    var cell: vec3<i32>;
    var slot: u32;
    var every = false;
    if (wg.x >= in_share) {
        let n = wg.x - in_share;
        if (share == 1u || n >= NEAR.x * NEAR.y * NEAR.z) {
            return;
        }
        cell = near_first + vec3<i32>(vec3<u32>(n % NEAR.x, (n / NEAR.x) % NEAR.y,
                                                n / (NEAR.x * NEAR.y)));
        slot = probe_slot(cell, grid.dims.xyz);
        every = true;
    } else {
        slot = wg.x * share + ((grid.dims.w >> 8u) % share);
        if (slot >= total) {
            return;
        }
        // The cell this slot holds now.
        let s = vec3<i32>(i32(slot % grid.dims.x), i32((slot / grid.dims.x) % grid.dims.y),
                          i32(slot / (grid.dims.x * grid.dims.y)));
        cell = grid.base.xyz + (((s - grid.base.xyz) % d) + d) % d;
        let rel = cell - near_first;
        if (share > 1u && all(rel >= vec3<i32>(0)) && all(rel < vec3<i32>(NEAR.xyz))) {
            return;
        }
    }
    let origin = probe_position(cell);
    // A Fibonacci sphere, turned at random for this probe and frame.
    let k = f32(li) + 0.5;
    let z = 1.0 - 2.0 * k / f32(RAYS);
    let r = sqrt(max(1.0 - z * z, 0.0));
    let a = k * 2.39996323;
    let turn = random_turn(slot * 0x9E3779B9u + (grid.dims.w >> 8u));
    let dir = turned(turn, vec3<f32>(r * cos(a), r * sin(a), z));
    var rq: ray_query;
    rayQueryInitialize(&rq, world_rays, RayDesc(0x1u, 0xFFu, 0.05, REACH, origin, dir));
    rayQueryProceed(&rq);
    let hit = rayQueryGetCommittedIntersection(&rq);
    var light = vec4<f32>(miss_light(dir), 0.0);
    var room = 0.0;
    if (hit.kind != RAY_QUERY_INTERSECTION_NONE) {
        room = select(0.0, 1.0, (ray_instances[hit.instance_index] & RAY_ROOM) != 0u);
        light = hit_light(dir, hit, 3.0, vec3<f32>(0.0));
    }
    // Each ray held to a few times the trace's mean.
    mean_light[li] = luma(light.rgb);
    workgroupBarrier();
    for (var step = 16u; step > 0u; step >>= 1u) {
        if (li < step) {
            mean_light[li] += mean_light[li + step];
        }
        workgroupBarrier();
    }
    let most = FIREFLY * mean_light[0] / f32(RAYS);
    let l = luma(light.rgb);
    if (l > most) {
        light = vec4<f32>(light.rgb * (most / l), light.w);
    }
    let y = vec4<f32>(0.282095, 0.488603 * dir);
    let norm = 4.0 * PI / f32(RAYS);
    sums[li] = light.r * y * norm;
    sums[li + 32u] = light.g * y * norm;
    sums[li + 64u] = light.b * y * norm;
    sums[li + 96u] = vec4<f32>(light.w, room, 0.0, 0.0);
    workgroupBarrier();
    for (var step = 16u; step > 0u; step >>= 1u) {
        if (li < step) {
            for (var c = 0u; c < 4u; c++) {
                sums[li + c * 32u] += sums[li + step + c * 32u];
            }
        }
        workgroupBarrier();
    }
    if (li != 0u) {
        return;
    }
    var p = probes[slot];
    let moved = any(vec3<i32>(p.state.xyz) != cell);
    let traces = select(p.life.x, 0.0, moved || afresh());
    let backs = sums[96].x / f32(RAYS);
    let trusted = 1.0 - smoothstep(BURIED.x, BURIED.y, backs);
    // A running mean over its first traces, then a slow blend: no one trace pops.
    let least = select(grid.spacing.w, grid.spacing.w / f32(share), every);
    let keep = 1.0 - max(1.0 / (traces + 1.0), least);
    p.r = mix(sums[0], p.r, keep);
    p.g = mix(sums[32], p.g, keep);
    p.b = mix(sums[64], p.b, keep);
    p.state = vec4<f32>(vec3<f32>(cell), mix(trusted, p.state.w, keep));
    p.life = vec4<f32>(min(traces + 1.0, 255.0), mix(sums[96].y / f32(RAYS), p.life.y, keep), 0.0, 0.0);
    probes[slot] = p;
}

// The mirrors' rays (`mirror_find`, then `mirror` over the pixels it found): the ray off smooth
// metal in a room, or off a mirror anywhere, through the world's solid surfaces near the eye, and
// the light leaving what it met, lit as a probe's ray's is: what stands off screen or behind what
// the frame shows (a body behind the eye) shows in the mirror.
@group(3) @binding(0) var m_depth: texture_depth_2d;
@group(3) @binding(1) var m_normal: texture_2d<f32>;
@group(3) @binding(2) var m_surface: texture_2d<f32>;
@group(3) @binding(3) var m_ids: texture_2d<u32>;
@group(3) @binding(4) var mirror_out: texture_storage_2d<rgba16float, write>;

// How far a mirror's ray reaches, metres, and the roughness from which metal mirrors nothing
// traced (lighting.wgsl's `METAL_MIRROR_ROUGH.y`).
const MIRROR_REACH: f32 = 60.0;
const MIRROR_ROUGHEST: f32 = 0.3;

// Interleaved gradient noise, as the lighting spreads its rays by (sun_shadow.wgsl).
fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 5.83715e-3))));
}

// The pixels found to trace (x, and y shifted by 16), and the trace's dispatch: its workgroups
// across, 1, 1, then how many pixels were found.
@group(3) @binding(5) var<storage, read_write> mirror_list: array<u32>;
@group(3) @binding(6) var<storage, read_write> mirror_args: array<atomic<u32>, 4>;
// The trace's workgroup.
const MIRROR_GROUP: u32 = 64u;

// Whether pixel `px` mirrors what stands round it: smooth metal in a room, a mirror anywhere.
fn mirror_wants(px: vec2<i32>) -> bool {
    let m = textureLoad(m_surface, px, 0);
    let bits = u32(m.a * 255.0 + 0.5);
    if (m.g <= 0.5 || (bits & G_WATER) != 0u || textureLoad(m_depth, px, 0) <= 0.0) {
        return false;
    }
    let kind = materials[textureLoad(m_ids, px, 0).r & ID_MATERIAL].kind;
    return kind == KIND_MIRROR || kind == KIND_PLAIN_MIRROR
        || ((bits & G_INDOOR) != 0u && m.r < MIRROR_ROUGHEST);
}

// Lists the pixels the mirrors' rays are traced from, and sizes the trace to them.
@compute @workgroup_size(8, 8)
fn mirror_find(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(m_depth)) || !mirror_wants(vec2<i32>(id.xy))) {
        return;
    }
    let k = atomicAdd(&mirror_args[3], 1u);
    if (k < arrayLength(&mirror_list)) {
        mirror_list[k] = id.x | (id.y << 16u);
        if (k % MIRROR_GROUP == 0u) {
            atomicMax(&mirror_args[0], k / MIRROR_GROUP + 1u);
        }
    }
}

@compute @workgroup_size(64)
fn mirror(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= min(atomicLoad(&mirror_args[3]), arrayLength(&mirror_list))) {
        return;
    }
    let w = mirror_list[id.x];
    let px = vec2<i32>(i32(w & 0xFFFFu), i32(w >> 16u));
    var out = vec4<f32>(0.0);
    let d = textureLoad(m_depth, px, 0);
    let m = textureLoad(m_surface, px, 0);
    let bits = u32(m.a * 255.0 + 0.5);
    let kind = materials[textureLoad(m_ids, px, 0).r & ID_MATERIAL].kind;
    let indoor = (bits & G_INDOOR) != 0u;
    let is_mirror = kind == KIND_MIRROR || kind == KIND_PLAIN_MIRROR;
    let p = vec2<f32>(px) + 0.5;
    let ndc = vec2<f32>(p.x / frame.params.z * 2.0 - 1.0, 1.0 - p.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
    let world = h.xyz / h.w;
    let n = oct_decode(textureLoad(m_normal, px, 0).xy);
    let r = reflect(normalize(world - frame.camera.xyz), n);
    // Spread as the lighting spreads it (`mirror_spread`).
    let a = 6.2831853 * ign(p);
    let b = ign(p + vec2<f32>(5.3, 1.7)) * 2.0 - 1.0;
    var rr = normalize(r + vec3<f32>(cos(a), sin(a), b) * select(m.r * 0.4 * smoothstep(0.06, 0.12, m.r), 0.0, is_mirror));
    if (dot(rr, n) <= 0.0) {
        rr = r;
    }
    let origin = world + n * (0.02 + distance(world, frame.camera.xyz) * 0.002);
    var rq: ray_query;
    rayQueryInitialize(&rq, world_rays, RayDesc(0x1u, 0xFFu, 0.0, MIRROR_REACH, origin, rr));
    rayQueryProceed(&rq);
    let hit = rayQueryGetCommittedIntersection(&rq);
    if (hit.kind != RAY_QUERY_INTERSECTION_NONE) {
        // A room's own fill, which the probes' light is half of in a room.
        let fill = select(vec3<f32>(0.0), room_kept(frame.indoor_light.rgb), indoor);
        out = vec4<f32>(hit_light(rr, hit, 1.0, fill).rgb, max(hit.t, 1e-3));
    }
    textureStore(mirror_out, px, out);
}
