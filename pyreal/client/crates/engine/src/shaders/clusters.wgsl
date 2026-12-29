// The light clusters: the view cut into tiles across and depth slices along (logarithmic), and
// for each cluster the frame's lamps whose reach touches its box, in view space. One workgroup a
// cluster; its invocations share the lamps between them. The first cluster's also work out each
// lamp's sway and flicker, which every pixel it lights then reads.

@group(1) @binding(0) var<storage, read> lamps: array<Lamp>;
@group(1) @binding(1) var<storage, read_write> cluster_counts: array<u32>;
@group(1) @binding(2) var<storage, read_write> cluster_lamps: array<u32>;

var<workgroup> found: atomic<u32>;

// The view distance slice `k` of the clusters begins at.
fn slice_start(k: u32) -> f32 {
    let n = frame.cluster_z.x;
    let f = frame.cluster_z.y;
    return n * pow(f / n, f32(k) / f32(frame.cluster.z));
}

// The view-space point under target pixel `p` at view distance `z`.
fn view_point(p: vec2<f32>, z: f32) -> vec3<f32> {
    let ndc = vec2<f32>(p.x / frame.params.z * 2.0 - 1.0, 1.0 - p.y / frame.params.w * 2.0);
    return vec3<f32>(ndc.x * frame.cluster_z.z * z, ndc.y * frame.cluster_z.w * z, -z);
}

// A lamp's flicker; a steady authored lamp in a room flickers as a flame does by the rooms' share
// of it (`frame.rooms_sway.y`).
fn room_flicker(l: Lamp) -> vec3<f32> {
    let kind = l.flags & 255u;
    let share = frame.rooms_sway.y;
    if (kind == 0u && share > 0.0 && (l.flags & 256u) != 0u && (l.flags & LAMP_AUTHORED) != 0u) {
        return mix(vec3<f32>(1.0), flicker(1u, l.slot >> 8u, l.range), share);
    }
    return flicker(kind, l.slot >> 8u, l.range);
}

// How far outside a room's box a lamp still lights: `lamp_light.wgsl`'s ROOM_SLACK.
const CLUSTER_SLACK: f32 = 0.15;

// Whether lamp `l` can light anything between `lo` and `hi` in the world: one of the rooms its light
// reaches stands there. A dungeon's lamps are mostly behind walls, and each one left in a cluster is
// held against all its rooms at every pixel.
fn lamp_enters(l: Lamp, lo: vec3<f32>, hi: vec3<f32>) -> bool {
    for (var j = 0u; j < min(l.rooms_count, 24u); j++) {
        let least = lamps[l.rooms_first + j].position - CLUSTER_SLACK;
        let most = lamps[l.rooms_first + j].colour + CLUSTER_SLACK;
        if (all(least <= hi) && all(most >= lo)) {
            return true;
        }
    }
    return l.rooms_count == 0u;
}

@compute @workgroup_size(64)
fn build(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let tiles = frame.cluster.xy;
    let cluster = wg.x + wg.y * tiles.x + wg.z * tiles.x * tiles.y;
    if (li == 0u) {
        atomicStore(&found, 0u);
    }
    let tile = f32(frame.lists.y);
    let p0 = vec2<f32>(wg.xy) * tile;
    let p1 = min(p0 + tile, frame.params.zw);
    let z0 = slice_start(wg.z);
    let z1 = slice_start(wg.z + 1u);
    var lo = vec3<f32>(1e30);
    var hi = vec3<f32>(-1e30);
    // The same corners' box in the world: the view turned back about the eye.
    var world_lo = vec3<f32>(1e30);
    var world_hi = vec3<f32>(-1e30);
    let turn = transpose(mat3x3<f32>(frame.view[0].xyz, frame.view[1].xyz, frame.view[2].xyz));
    for (var k = 0u; k < 8u; k++) {
        let p = select(p0, p1, vec2<bool>((k & 1u) != 0u, (k & 2u) != 0u));
        let q = view_point(p, select(z0, z1, (k & 4u) != 0u));
        lo = min(lo, q);
        hi = max(hi, q);
        let w = turn * (q - frame.view[3].xyz);
        world_lo = min(world_lo, w);
        world_hi = max(world_hi, w);
    }
    workgroupBarrier();
    let count = frame.cluster.w;
    for (var i = li; i < count; i += 64u) {
        let l = lamps[i];
        if (cluster == 0u) {
            let sway = bitcast<vec3<u32>>(lamp_sway(l, frame.sun_light.w));
            let flame = bitcast<vec3<u32>>(room_flicker(l));
            let at = lamp_now_at(i);
            for (var j = 0u; j < 3u; j++) {
                cluster_lamps[at + j] = sway[j];
                cluster_lamps[at + 3u + j] = flame[j];
            }
        }
        let c = (frame.view * vec4<f32>(l.position, 1.0)).xyz;
        let d = max(max(lo - c, c - hi), vec3<f32>(0.0));
        let r = lamp_reach(l);
        if (dot(d, d) <= r * r && lamp_enters(l, world_lo, world_hi)) {
            let k = atomicAdd(&found, 1u);
            if (k < CLUSTER_MOST) {
                cluster_lamps[cluster * CLUSTER_MOST + k] = i;
            }
        }
    }
    workgroupBarrier();
    if (li == 0u) {
        cluster_counts[cluster] = min(atomicLoad(&found), CLUSTER_MOST);
    }
}
