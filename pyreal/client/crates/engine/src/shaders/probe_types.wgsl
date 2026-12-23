// The bounce light's probes: a grid round the eye, each probe the light arriving from every way
// as first-order spherical harmonics per colour, and how far it is to be trusted. The grid scrolls
// with the eye a cell at a time; a probe's slot is its cell modulo the grid.

struct ProbeGrid {
    // The grid's first cell (its lowest corner), in cells; w: the probes' lamps.
    base: vec4<i32>,
    // Probes across, along, up; w: the frame's share of the probes being traced (its index).
    dims: vec4<u32>,
    // The spacing, metres (x, y, z); w: the least of a new trace a settled probe takes.
    spacing: vec4<f32>,
    // The sun the rays meet, wherever the eye looks; w: 1 where the eye's place sees the sky.
    sun: vec4<f32>,
}

// One probe: red, green and blue (each the constant then the three linear terms), then its
// cell (xyz) and its weight (w: 0 untraced or buried, 1 trusted, eased between), and its traces
// so far (life.x), and the share of its rays that meet a room (life.y).
struct Probe {
    r: vec4<f32>,
    g: vec4<f32>,
    b: vec4<f32>,
    state: vec4<f32>,
    life: vec4<f32>,
}

// The share of rays meeting a room over which a probe goes from standing outside to inside.
const PROBE_INSIDE: vec2<f32> = vec2<f32>(0.3, 0.5);

// How far a probe of `life` stands inside a room.
fn probe_inside(life: vec4<f32>) -> f32 {
    return smoothstep(PROBE_INSIDE.x, PROBE_INSIDE.y, life.y);
}

fn probe_slot(cell: vec3<i32>, dims: vec3<u32>) -> u32 {
    let d = vec3<i32>(dims);
    let s = ((cell % d) + d) % d;
    return u32(s.x) + u32(s.y) * dims.x + u32(s.z) * dims.x * dims.y;
}

// The cosine lobe of a surface facing `n`, convolved with the radiance (stored times pi):
// A0 = pi and A1 = 2 pi / 3, over pi.
fn probe_lobe(n: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(0.282095, 0.488603 * 2.0 / 3.0 * n);
}

// The irradiance (scene units) a probe's red, green and blue give a surface of `lobe`.
fn probe_eval(r: vec4<f32>, g: vec4<f32>, b: vec4<f32>, lobe: vec4<f32>) -> vec3<f32> {
    return max(vec3<f32>(dot(r, lobe), dot(g, lobe), dot(b, lobe)), vec3<f32>(0.0));
}
