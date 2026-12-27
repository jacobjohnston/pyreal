// A storm's bolts in the sky (sky_bolts.rs): a strike's channels from where it starts in the clouds
// down to the land or along the clouds' base, each piece a ribbon on the screen: a hot core a pixel
// or two wide in a soft glow. Added to the lit picture, behind whatever stands nearer.

struct SkyStrike {
    // xy: where it starts, metres east and north of the eye; z: how far over the eye the clouds'
    // base is, metres; w: how bright it is now, 0 to 1.
    at: vec4<f32>,
    // xy: where it meets the land, metres east and north of the eye; zw unused.
    foot: vec4<f32>,
}

struct SkyPiece {
    // xyz: an end, metres east and north of the strike's start and its height between the land (0)
    // and the clouds' base (1); w: how bright the piece is.
    a: vec4<f32>,
    b: vec4<f32>,
}

@group(1) @binding(0) var<uniform> sky_strike: SkyStrike;
@group(1) @binding(1) var<storage, read> sky_pieces: array<SkyPiece>;

// How bright a whole channel's core is at a full flash, in multiples of white, and its glow's share.
const SKY_BOLT_CORE: f32 = 7.0;
const SKY_BOLT_GLOW: f32 = 0.05;
// A core's and a glow's reach, pixels of a picture 1080 high, and how far out the ribbon goes, glows.
const SKY_BOLT_WIDE: vec2<f32> = vec2<f32>(1.1, 9.0);
const SKY_BOLT_CARD: f32 = 2.2;
// The glow's colour; the core burns near white.
const SKY_BOLT_HUE: vec3<f32> = vec3<f32>(0.62, 0.7, 1.0);
// How far off the rain's haze dims a bolt to about a third, metres.
const SKY_BOLT_FAR: f32 = 5000.0;

struct SkyBoltOut {
    @builtin(position) clip: vec4<f32>,
    // Across the piece and along it from its start, pixels.
    @location(0) @interpolate(linear) at: vec2<f32>,
    // Its length, its core's and its glow's reach, pixels, and how bright it is.
    @location(1) @interpolate(flat) shape: vec4<f32>,
}

// The land's height at render-space `p`, or a little under the eye where no far land is known.
fn sky_bolt_foot(p: vec2<f32>) -> f32 {
    if (!far_heights_on()) {
        return frame.camera.z - 60.0;
    }
    return water_vertex(vec2<i32>(round((p - far_rings.origin) / LAND_CELL)), true).height;
}

@vertex
fn vs_sky_bolt(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> SkyBoltOut {
    var out: SkyBoltOut;
    // The first is the whole sky, unlit: the upscaler takes it anew while the lightning is on it,
    // or its history keeps patches of the dark one.
    if (i == 0u) {
        out.clip = vec4<f32>(array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0))[min(v, 2u)], 0.0, 1.0);
        out.shape = vec4<f32>(-1.0, 0.0, 0.0, sky_strike.at.w);
        return out;
    }
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    let piece = sky_pieces[i - 1u];
    let start = frame.camera.xy + sky_strike.at.xy;
    let top = frame.camera.z + sky_strike.at.z;
    let foot = min(sky_bolt_foot(frame.camera.xy + sky_strike.foot.xy), top - 100.0);
    let a = frame.view_proj * vec4<f32>(start + piece.a.xy, mix(foot, top, piece.a.z), 1.0);
    let b = frame.view_proj * vec4<f32>(start + piece.b.xy, mix(foot, top, piece.b.z), 1.0);
    let bright = piece.a.w * sky_strike.at.w;
    if (a.w < 1.0 || b.w < 1.0 || bright < 1e-3) {
        return out;
    }
    let size = frame.params.zw;
    let pa = a.xy / a.w * size * 0.5;
    let pb = b.xy / b.w * size * 0.5;
    let len = max(distance(pa, pb), 1e-3);
    let along = (pb - pa) / len;
    let across = vec2<f32>(-along.y, along.x);
    let scale = size.y / 1080.0;
    // A fainter channel is a thinner one, and never under a pixel.
    let core = max(SKY_BOLT_WIDE.x * scale * mix(0.6, 1.3, piece.a.w), 0.75);
    let glow = SKY_BOLT_WIDE.y * scale * mix(0.5, 1.2, piece.a.w);
    let half = glow * SKY_BOLT_CARD;
    let corner = array<vec2<f32>, 6>(vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
                                     vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0))[v];
    let y = mix(-half, len + half, corner.y);
    let p = (pa + along * y + across * corner.x * half) / (size * 0.5);
    let w = mix(a.w, b.w, corner.y);
    out.clip = vec4<f32>(p * w, mix(a.z, b.z, corner.y), w);
    out.at = vec2<f32>(corner.x * half, y);
    let far = exp(-length(sky_strike.at.xy) / SKY_BOLT_FAR);
    out.shape = vec4<f32>(len, core, glow, bright * far);
    return out;
}

// About erf(x), within a few thousandths.
fn sky_bolt_erf(x: f32) -> f32 {
    let t = clamp(x, -3.0, 3.0);
    return tanh(1.128 * t + 0.1009 * t * t * t);
}

// A piece's share of a line of light `r` wide at `p`: the pieces of a channel add up to one line.
fn sky_bolt_line(p: vec2<f32>, len: f32, r: f32) -> f32 {
    return exp(-p.x * p.x / (r * r)) * 0.5 * (sky_bolt_erf((len - p.y) / r) - sky_bolt_erf(-p.y / r));
}

struct SkyBoltSeen {
    @location(0) colour: vec4<f32>,
    @location(1) reactive: vec4<f32>,
}

@fragment
fn fs_sky_bolt(in: SkyBoltOut) -> SkyBoltSeen {
    if (in.shape.x < 0.0) {
        return SkyBoltSeen(vec4<f32>(0.0), vec4<f32>(smoothstep(0.02, 0.2, in.shape.w)));
    }
    let core = sky_bolt_line(in.at, in.shape.x, in.shape.y);
    let glow = sky_bolt_line(in.at, in.shape.x, in.shape.z) * SKY_BOLT_GLOW;
    let c = (mix(SKY_BOLT_HUE, vec3<f32>(1.0), 0.75) * core + SKY_BOLT_HUE * glow) * SKY_BOLT_CORE * in.shape.w;
    var out: SkyBoltSeen;
    out.colour = vec4<f32>(c, 0.0);
    // It comes and goes in a frame: the history must not hold it.
    out.reactive = vec4<f32>(clamp(luma(c) * 2.0, 0.0, 1.0));
    return out;
}
