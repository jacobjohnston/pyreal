// Flames' flicker, shared by what lights with them and what draws them.

// Gradient noise at `t`, about -1 to 1, for a flame's `seed` and `channel` (render-hifi's flicker).
fn flame_noise(seed: u32, channel: u32, t: f32) -> f32 {
    let at = floor(t);
    let f = t - at;
    let i = u32(i32(at));
    var h0 = i * 0x9E3779B1u + seed + channel * 0x85EBCA77u;
    var h1 = (i + 1u) * 0x9E3779B1u + seed + channel * 0x85EBCA77u;
    h0 = (h0 ^ (h0 >> 15u)) * 0xC2B2AE3Du;
    h0 = (h0 ^ (h0 >> 13u)) * 0x27D4EB2Fu;
    h0 ^= h0 >> 16u;
    h1 = (h1 ^ (h1 >> 15u)) * 0xC2B2AE3Du;
    h1 = (h1 ^ (h1 >> 13u)) * 0x27D4EB2Fu;
    h1 ^= h1 >> 16u;
    let a = (f32(h0) / 4294967295.0 * 4.0 - 2.0) * f;
    let b = (f32(h1) / 4294967295.0 * 4.0 - 2.0) * (f - 1.0);
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return clamp(a + (b - a) * s, -1.0, 1.0);
}

// What a flickering lamp's colour is multiplied by now (render-hifi's Flame Flicker): a flame's
// band-limited dance, faster the smaller it is, ducking in gusts; embers' slow breath. Less light
// is redder light.
fn flicker(kind: u32, seed: u32, range: f32) -> vec3<f32> {
    if (kind == 0u) {
        return vec3<f32>(1.0);
    }
    let t = frame.sun_light.w;
    var k = 1.0;
    if (kind == 1u || kind == 3u) {
        // A flame about a twentieth as wide as its light reaches; a creature of fire's (3) twice
        // as quick and deeper, ducking harder and oftener, as a candle flutters.
        let lively = kind == 3u;
        let size = clamp(range / 1.5 * 0.05, 0.03, 2.0);
        let pulse = clamp(select(1.5, 3.0, lively) / sqrt(size), select(0.8, 2.0, lively), select(4.0, 8.0, lively));
        let wander = flame_noise(seed, 0u, t * pulse) * 0.57 + flame_noise(seed, 1u, t * pulse * 2.13) * 0.29
            + flame_noise(seed, 2u, t * pulse * 4.37) * 0.14;
        let gust = max(flame_noise(seed, 3u, t * select(0.31, 0.9, lively)) - 0.25, 0.0) / 0.75;
        k = 1.0 + select(0.32, 0.5, lively) * wander - select(0.14, 0.3, lively) * gust * gust;
    } else {
        k = 1.0 + 0.24 * flame_noise(seed, 7u, t * 0.35) + 0.08 * flame_noise(seed, 8u, t * 0.9);
    }
    let d = k - 1.0;
    return k * vec3<f32>(1.0, max(1.0 + 0.35 * d, 0.0), max(1.0 + 0.8 * d, 0.0));
}
