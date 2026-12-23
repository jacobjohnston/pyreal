// What changes slowly over the wet ground, at half size for the lighting to read by depth
// (`half_size`): how open it is to the rain (r), the puddles (g) and the damp round them (b) before
// the surface's own slant, and how much of the land is hard ground (a).

@group(1) @binding(0) var g_depth: texture_depth_2d;
@group(1) @binding(1) var g_normal: texture_2d<f32>;
@group(1) @binding(2) var g_material: texture_2d<f32>;
@group(1) @binding(3) var shelter_map: texture_depth_2d;
@group(1) @binding(4) var roofs: texture_2d<f32>;
@group(1) @binding(5) var wet_out: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn wet_ground(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(wet_out))) {
        return;
    }
    let px = min(vec2<i32>(id.xy * 2u), vec2<i32>(frame.params.zw) - 1);
    let d = textureLoad(g_depth, px, 0);
    let bits = u32(textureLoad(g_material, px, 0).a * 255.0 + 0.5);
    if (d <= 0.0 || (bits & G_INDOOR) != 0u) {
        textureStore(wet_out, id.xy, vec4<f32>(0.0));
        return;
    }
    let at = (vec2<f32>(px) + 0.5) / frame.params.zw;
    let h = frame.inv_view_proj * vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, d, 1.0);
    let world = h.xyz / h.w;
    let n = oct_decode(textureLoad(g_normal, px, 0).xy);
    var out = vec4<f32>(0.0);
    // A wall is read a step out from its face, clear of its own top.
    out.r = 1.0 - shelter_share(world + vec3<f32>(n.xy * 0.35, 0.0), 0.4);
    // The grass too, whose texels the ground seen between its blades may have to read.
    if (out.r > 0.0 && (bits & (G_TERRAIN | G_FOLIAGE)) != 0u) {
        out = vec4<f32>(out.r, puddle_at(world), hard_ground(world.xy));
    }
    textureStore(wet_out, id.xy, out);
}
