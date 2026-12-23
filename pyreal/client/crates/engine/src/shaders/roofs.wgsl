// The shelter map's highest and lowest over each metre of it (as depth, 1 for nothing there) and as
// far round as `shelter_share` reads, so one read says a place is clear of any roof's edge.

@group(0) @binding(0) var shelter_map: texture_depth_2d;
@group(0) @binding(1) var roofs_out: texture_storage_2d<rg32float, write>;

// The shelter map's texels each way to one of these, and how many past them the patch can reach
// (0.6 m).
const ROOF_TEXELS: i32 = 8;
const ROOF_PAST: i32 = 5;

@compute @workgroup_size(8, 8)
fn roofs(@builtin(global_invocation_id) id: vec3<u32>) {
    let side = vec2<i32>(textureDimensions(shelter_map));
    let start = vec2<i32>(id.xy) * ROOF_TEXELS - ROOF_PAST;
    let end = vec2<i32>(id.xy) * ROOF_TEXELS + ROOF_TEXELS + ROOF_PAST;
    var high = 1.0;
    var low = 0.0;
    // Past the map's edge nothing stands.
    if (any(start < vec2<i32>(0)) || any(end > side)) {
        low = 1.0;
    }
    let first = max(start, vec2<i32>(0));
    let last = min(end, side);
    for (var y = first.y; y < last.y; y++) {
        for (var x = first.x; x < last.x; x++) {
            let d = textureLoad(shelter_map, vec2<i32>(x, y), 0);
            high = min(high, d);
            low = max(low, d);
        }
    }
    textureStore(roofs_out, vec2<i32>(id.xy), vec4<f32>(high, low, 0.0, 0.0));
}
