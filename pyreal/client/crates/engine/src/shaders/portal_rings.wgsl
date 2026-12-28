// Portal space's own wall and veil (`portal.wgsl`, which this follows in one module) drawn on the
// meshes of `portal_light.rs` in place of the march: the same patterns, worked out a pixel, where
// the mesh says a ray meets them. A trial behind `diagnose.txt`.

const RING_NEAR: f32 = 0.1;
const RING_DEEP: f32 = 4000.0;
const RING_VEIL: f32 = 0.7;

struct RingOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) out_way: vec3<f32>,
}

// A ring's point: `at` its metres ahead of the eye and its angle round. Instance 1 is the veil.
@vertex
fn vs_rings(@location(0) at: vec2<f32>, @builtin(instance_index) inst: u32) -> RingOut {
    let z = P.eye.z + at.x;
    let share = select(1.0, RING_VEIL, inst == 1u);
    let round = vec2<f32>(cos(at.y), sin(at.y));
    let world = vec3<f32>(spine(z) + radius(z) * share * round, z);
    let slope = vec2<f32>(
        P.path_a.x * P.path_f.x * cos(z * P.path_f.x + P.path_p.x) + P.path_a.y * P.path_f.y * cos(z * P.path_f.y + P.path_p.y),
        P.path_a.z * P.path_f.z * cos(z * P.path_f.z + P.path_p.z) + P.path_a.w * P.path_f.w * cos(z * P.path_f.w + P.path_p.w),
    );
    let swell = P.shape.x * P.shape.y * P.shape.z * cos(z * P.shape.z + P.shape.w);
    let rel = world - P.eye.xyz;
    let w = dot(rel, P.fwd.xyz);
    var o: RingOut;
    o.clip = vec4<f32>(dot(rel, P.right.xyz) / P.right.w, dot(rel, P.up.xyz) / P.up.w, (w - RING_NEAR) * RING_DEEP / (RING_DEEP - RING_NEAR), w);
    o.world = world;
    o.out_way = vec3<f32>(round, -(dot(slope, round) + swell * share));
    return o;
}

@fragment
fn fs_rings_wall(in: RingOut) -> @location(0) vec4<f32> {
    let rel = in.world - P.eye.xyz;
    let t = length(rel);
    let rd = rel / max(t, 1e-3);
    if (t > FAR) {
        discard;
    }
    var col = wall(in.world, rd, t);
    // The core's glow, taking the view to leave the spine evenly on its way to the wall, with what
    // the march's long first steps add.
    let fall = 0.6 * P.shape.x / max(t, 1.0) + 0.012;
    let core = (1.0 - exp(-fall * t)) / fall + P.shape.x * (0.35 + 0.18 * exp(-t / (3.0 * P.shape.x)));
    col = col + P.streak.rgb * core * 0.003;
    let to = P.light.xyz - P.eye.xyz;
    let along = dot(to, rd);
    if (along > 0.0 && along < t) {
        let miss = length(to - rd * along);
        let reach = P.light.w;
        col = col + P.glow.rgb * P.glow.w * (exp(-miss * miss / (reach * reach)) * 6.0
            + exp(-miss / (reach * 6.0)) * 0.15);
    }
    return vec4<f32>(col * P.fwd.w, 1.0);
}

@fragment
fn fs_rings_veil(in: RingOut) -> @location(0) vec4<f32> {
    if (dot(in.world - P.eye.xyz, in.out_way) <= 0.0) {
        discard;
    }
    let v = veil(in.world);
    return vec4<f32>(v.rgb * P.fwd.w, v.a);
}

// What `fs_portal` lays over its tunnel, as it draws it: the streaks, the world's last picture round
// the hole as it opens, the burning rim and the flash. Its alpha is how much of the tunnel it hides.
@fragment
fn fs_rings_over(in: VsOut) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let aspect = P.view.x;
    let span = length(vec2<f32>(aspect, 1.0));
    let side = P.hole.w;
    let off = (ndc - P.hole.xy) * vec2<f32>(aspect, 1.0) / span;
    let r = length(off);
    let h = P.hole.z;
    let edge = 0.015 + 0.03 * h;
    var world = 0.0;
    if (side > 0.5) {
        world = smoothstep(h - edge, h + edge, r);
    }
    var col = P.streak.rgb * streaks(ndc, P.hole.xy) * P.warp.w * P.fwd.w * (1.0 - world);
    if (world > 0.001) {
        let ang = atan2(off.y, off.x);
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
    if (abs(side) > 0.5) {
        let ang = atan2(off.y, off.x);
        let ragged = (noise3(vec3<f32>(cos(ang) * 3.0, sin(ang) * 3.0, P.eye.w * 2.5)) - 0.5) * edge * 2.0;
        let x = (r - h - ragged) / edge;
        col = col + (P.streak.rgb * 3.0 * exp(-x * x * 4.0) + P.spark.rgb * 0.35 * exp(-x * x * 0.35)) * P.view.z;
    }
    col = col + (P.glow.rgb + P.streak.rgb) * 0.5 * P.warp.y;
    return vec4<f32>(col, world);
}
