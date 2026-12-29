// Auto-exposure: a histogram of the frame's light (the pre-exposure taken back out), its middle
// share averaged in log2, and the exposure that brings it to the key, eased toward as an eye
// adapts. A manual exposure is written as it is.

struct ExposureParams {
    // x: the histogram's lowest log2 light; y: 1 over its log2 span; zw: the target's size.
    range: vec4<f32>,
    // x: the key the mean is brought to; y, z: the least and the most exposure; w: seconds since
    // the last frame.
    key: vec4<f32>,
    // x: how fast the eye adapts toward a brighter exposure (into the dark), y: toward a dimmer
    // one, per second; z: 1 to take the target at once; w: a manual exposure (0 for automatic).
    rate: vec4<f32>,
    // x, y: the shares of the frame, darkest first, between which the mean is taken; z: the
    // key's share kept at night; w: the mean log2 light at and above which the whole key is kept.
    trim: vec4<f32>,
    // x: the share of the frame, darkest first, whose brightness is guarded; y: the most that
    // brightness may be once exposed; z: the mean log2 light over which the key rises; w: the
    // share of each stop past it the key keeps.
    guard: vec4<f32>,
    // x: how many times the exposure in force is taken as the eye walks into or out of a room
    // sealed from the sky.
    carry: vec4<f32>,
}

// The most stops bright ground raises the key.
const BRIGHT_MOST: f32 = 1.0;
// The shares of a pixel's light drawn at its own brightness (a spell's glow, a flame, a luminous
// picture) between which the world behind it goes unseen: under so much, what is left is lost in
// the half floats. The eye holds its exposure by the share of the frame it cannot see past.
const HIDDEN: vec2<f32> = vec2<f32>(0.4, 0.8);
// How much the eye holds for each share of the frame unseen, and the most it holds: past it the
// eye still adapts, slowly, to what it can see.
const HELD: vec2<f32> = vec2<f32>(2.0, 0.9);
// The weights' scale, so a pixel partly unseen still counts.
const WEIGHT_SCALE: f32 = 16.0;
// The histogram's last bin holds the unseen pixels' weight; the light's bins are those before it.
const UNSEEN: u32 = 255u;
const LIGHT_BINS: f32 = 253.0;

@group(1) @binding(0) var<uniform> ep: ExposureParams;
@group(1) @binding(1) var hdr: texture_2d<f32>;
// Bin 0 black, then the light's bins, then the unseen weight.
@group(1) @binding(2) var<storage, read_write> histogram: array<atomic<u32>, 256>;
// [0] the exposure in force, [1] the mean log2 light, [2] the target, [3] unused.
@group(1) @binding(3) var<storage, read_write> state: array<f32, 4>;
// The G-buffer's material target: molten rock's glow is left out, so the rest is seen as without
// it.
@group(1) @binding(4) var g_material: texture_2d<f32>;
// The light the translucent pass's additive draws added (pre-exposed luma).
@group(1) @binding(5) var added: texture_2d<f32>;

var<workgroup> bins: array<atomic<u32>, 256>;

// One texel in four, weighted toward the middle of the frame, the light drawn at its own brightness
// taken out: the eye adapts to the world behind it, or to none where that is lost.
@compute @workgroup_size(16, 16)
fn build_histogram(@builtin(global_invocation_id) gid: vec3<u32>,
                   @builtin(local_invocation_index) li: u32) {
    atomicStore(&bins[li], 0u);
    workgroupBarrier();
    let px = gid.xy * 2u;
    if (f32(px.x) < ep.range.z && f32(px.y) < ep.range.w
        && (u32(textureLoad(g_material, vec2<i32>(px), 0).a * 255.0 + 0.5) & G_GLOWS) == 0u) {
        let seen = luma(textureLoad(hdr, vec2<i32>(px), 0).rgb);
        let add = clamp(textureLoad(added, vec2<i32>(px), 0).r, 0.0, seen);
        let l = (seen - add) / max(pre_exposure(), 1e-30);
        var bin = 0u;
        if (l > 1e-12) {
            bin = u32(clamp((log2(l) - ep.range.x) * ep.range.y, 0.0, 1.0) * LIGHT_BINS) + 1u;
        }
        let uv = (vec2<f32>(px) + 0.5) / ep.range.zw - 0.5;
        let w = mix(4.0, 1.0, clamp(length(uv) * 1.6, 0.0, 1.0)) * WEIGHT_SCALE;
        let hidden = smoothstep(HIDDEN.x, HIDDEN.y, add / max(seen, 1e-30));
        atomicAdd(&bins[bin], u32(w * (1.0 - hidden) + 0.5));
        atomicAdd(&bins[UNSEEN], u32(w * hidden + 0.5));
    }
    workgroupBarrier();
    atomicAdd(&histogram[li], atomicLoad(&bins[li]));
}

// The eye steps from one scale of light to another: its exposure steps with it, and it adapts from
// there.
@compute @workgroup_size(1)
fn carry() {
    if (ep.rate.w <= 0.0) {
        state[0] *= ep.carry.x;
    }
}

var<workgroup> counts: array<u32, 256>;

@compute @workgroup_size(256)
fn average(@builtin(local_invocation_index) i: u32) {
    counts[i] = atomicLoad(&histogram[i]);
    atomicStore(&histogram[i], 0u);
    workgroupBarrier();
    if (i != 0u) {
        return;
    }
    if (ep.rate.w > 0.0) {
        state[0] = ep.rate.w;
        state[2] = ep.rate.w;
        return;
    }
    // Black (bin 0) is left out: the empty dark of a dungeon is not what the eye looks at.
    var total = 0.0;
    for (var k = 1u; k < UNSEEN; k++) {
        total += f32(counts[k]);
    }
    let unseen = f32(counts[UNSEEN]) / max(f32(counts[UNSEEN]) + total, 1.0);
    let lo = total * ep.trim.x;
    let hi = total * ep.trim.y;
    let bright = total * ep.guard.x;
    var at = 0.0;
    var sum = 0.0;
    var n = 0.0;
    var highlight = ep.range.x;
    for (var k = 1u; k < UNSEEN; k++) {
        let c = f32(counts[k]);
        let take = max(min(at + c, hi) - max(at, lo), 0.0);
        let centre = (f32(k - 1u) + 0.5) / LIGHT_BINS / ep.range.y + ep.range.x;
        sum += take * centre;
        n += take;
        if (at < bright) {
            highlight = centre;
        }
        at += c;
    }
    let mean = select(log2(ep.key.x), sum / max(n, 1e-6), n > 0.0);
    // The dark is seen as dark: under the dimmest light the key falls, so a night is drawn
    // darker than a day, the eye adapting only so far.
    var key = ep.key.x * mix(ep.trim.z, 1.0, smoothstep(ep.trim.w - 12.0, ep.trim.w, mean));
    // Bright ground is seen as bright: past a meadow's noon the key rises, at most a stop.
    key *= exp2(min(max(mean - ep.guard.z, 0.0) * ep.guard.w, BRIGHT_MOST));
    // In the dark the brightest few hundredths (lamp pools, a brazier's glow) are kept from
    // burning out; by day the sky is let be.
    let dark = 1.0 - smoothstep(ep.trim.w - 6.0, ep.trim.w, mean);
    let guard = log2(ep.guard.y) - highlight + (1.0 - dark) * 30.0;
    let guarded = exp2(min(log2(key) - mean, guard));
    var target_e = clamp(guarded, ep.key.y, ep.key.z);
    var e = target_e;
    let prev = state[0];
    if (ep.rate.z < 0.5 && prev > 0.0) {
        target_e = exp2(mix(log2(target_e), log2(prev), min(unseen * HELD.x, HELD.y)));
        let rate = select(ep.rate.y, ep.rate.x, target_e > prev);
        let k = 1.0 - exp(-ep.key.w * rate);
        e = exp2(mix(log2(prev), log2(target_e), k));
    }
    state[0] = e;
    state[1] = mean;
    state[2] = target_e;
}
