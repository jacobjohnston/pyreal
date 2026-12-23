// How much of the ground a roof keeps the rain and snow off. The including shader binds `shelter_map`
// and `roofs`, the highest and lowest of it round each metre (roofs.wgsl).

// The share of the ground round `p` something shelters, over a patch half a metre across whose
// middle wanders with the world's noise, so the dry ground under a roof's edge ends in a soft,
// uneven line rather than in the map's texels.
fn shelter_share(p: vec3<f32>, margin: f32) -> f32 {
    if (frame.rain.x <= 0.0) {
        return 0.0;
    }
    let at = (p.xy - frame.shelter.xy) / frame.shelter.z;
    if (any(abs(at) >= vec2<f32>(1.0))) {
        return 0.0;
    }
    // Wholly open or wholly under a roof as far as the patch can wander, nearly everywhere: one read
    // of the roofs says so, and there is no edge to soften.
    let side = vec2<f32>(textureDimensions(roofs));
    let d = textureLoad(roofs, vec2<i32>(vec2<f32>(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5) * side), 0).xy;
    let height = frame.shelter.w - d * frame.rain.x;
    if (d.x >= 1.0 || height.x <= p.z + margin) {
        return 0.0;
    }
    if (d.y < 1.0 && height.y > p.z + margin) {
        return 1.0;
    }
    let wander = vec2<f32>(land_noise(p.xy, 0.77), land_noise(p.xy + vec2<f32>(37.1, 11.3), 0.77))
        - vec2<f32>(0.5);
    let centre = p.xy + wander * 0.7;
    var n = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let o = vec2<f32>(f32(i), f32(j)) * 0.25;
            n += sheltered(vec3<f32>(centre + o, p.z), margin);
        }
    }
    return smoothstep(0.0, 1.0, n / 9.0);
}
