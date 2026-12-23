// The check of bulk drawing (`bulk.rs`): draw `k` paints pixel `k` of a row with what it was given.
// Its first instance is `3k + 1`, its base vertex `5k`, and its index run is told by the vertex.
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) seen: u32,
}

@vertex
fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    let k = (instance - 1u) / 3u;
    let at = vertex - k * 5u;
    let corner = array(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(0.5, 3.0))[at % 3u];
    var out: Out;
    out.position = vec4((f32(k) + corner.x) / 32.0 - 1.0, corner.y, 0.5, 1.0);
    out.seen = instance + 1000u * (at / 3u);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) u32 {
    return in.seen;
}
