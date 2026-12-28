// Surges: a font of magical energy thrown up in bursts (`surge.rs`). Each burst is a record past
// the particles (`Particles::surges`): its heart and reach, its age, strength, seed and kind, its
// colour and the clock; its material word is the burst picture's slot. A burst is one card turned
// to the eye, added: arcs of light struck out from a hollow heart, white at their cores in a glow
// of the font's colour. The arcs come from the burst picture (`surge::picture`), which keeps the
// distance to four sets of arcs, one a channel: a pixel reads it twice, each read turned its own
// way and struck anew a few times a second, and draws each arc as fine as the pixel from its
// distance. The font's foot is a soft heart of light (kind 1), and the sparks it throws are motes
// (kind 2). No loop: a burst costs two picture reads a pixel.

// How bright an arc's core and its glow are, in multiples of its picture's white; the heart's.
const SURGE_GAIN: vec3<f32> = vec3<f32>(2.6, 0.7, 1.4);
// How often a read's arcs strike again, a second; and how far their light falls between strikes.
const SURGE_STRIKES: f32 = 7.0;
const SURGE_DIP: f32 = 0.55;
// An arc's core's half width, metres, and how much of its burst's reach is added to it; its
// glow's width over its core's.
const SURGE_CORE: vec2<f32> = vec2<f32>(0.018, 0.012);
const SURGE_GLOW: f32 = 5.0;
// A fork's width and light, of an arc's.
const SURGE_FORK: vec2<f32> = vec2<f32>(0.6, 0.6);
// How far from an arc the burst picture keeps the distance, of its half (`surge::PICTURE_KEPT`).
const SURGE_KEPT: f32 = 0.1;
// The hollow heart's radius, of the burst's reach; the haze that binds a burst's arcs.
const SURGE_HOLLOW: f32 = 0.09;
const SURGE_HAZE: f32 = 0.1;
// How near what stands behind it a burst still shows whole, metres.
const SURGE_FADE: f32 = 0.35;
const SURGE_TURN: f32 = 6.2831853;

struct SurgeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // Across the card, -1 to 1.
    @location(1) at: vec2<f32>,
    // Its age, strength, seed and kind.
    @location(2) @interpolate(flat) shape: vec4<f32>,
    // Its colour, and the clock.
    @location(3) @interpolate(flat) colour: vec4<f32>,
    // Its reach, metres.
    @location(4) @interpolate(flat) reach: f32,
    // Each read's turn (its cosine and sine, the second read's mirrored) and how bright it is
    // since it last struck; the burst picture's slot.
    @location(5) @interpolate(flat) turns: vec4<f32>,
    @location(6) @interpolate(flat) flash: vec2<f32>,
    @location(7) @interpolate(flat) slot: u32,
}

// 0 to 1 dealt by `n`.
fn surge_hash(n: u32) -> f32 {
    var x = n * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x >> 8u) / 16777216.0;
}

@vertex
fn vs_surge(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> SurgeOut {
    let r = particles[i];
    let centre = r.m0.xyz;
    let to = normalize(frame.camera.xyz - centre);
    var right = cross(vec3<f32>(0.0, 0.0, 1.0), to);
    if (dot(right, right) < 1e-6) {
        right = vec3<f32>(1.0, 0.0, 0.0);
    }
    right = normalize(right);
    let up = cross(to, right);
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let q = corners[vi];
    // A spark is a few pixels across however far it is.
    let half = select(r.m0.w, max(r.m0.w, distance(frame.camera.xyz, centre) * 0.0022), r.m1.w > 1.5);
    let world = centre + (right * q.x + up * q.y) * half;
    var out: SurgeOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.at = q;
    out.shape = r.m1;
    out.colour = r.m2;
    out.reach = half;
    out.slot = r.material;
    // Each read strikes again on its own beat, turned another way each time.
    let seed = u32(r.m1.z);
    let beats = r.m2.w * SURGE_STRIKES * (vec2<f32>(0.7) + 0.6 * vec2<f32>(surge_hash(seed ^ 0x51u), surge_hash(seed ^ 0xA7u)))
        + vec2<f32>(surge_hash(seed), surge_hash(seed ^ 0x3Du) + 0.5) * 8.0;
    let ta = surge_hash(seed ^ (u32(floor(beats.x)) * 0x85EBCA6Bu)) * SURGE_TURN;
    let tb = surge_hash(seed ^ 0x27D4EB2Fu ^ (u32(floor(beats.y)) * 0x85EBCA6Bu)) * SURGE_TURN;
    out.turns = vec4<f32>(cos(ta), sin(ta), cos(tb), sin(tb));
    out.flash = vec2<f32>(1.0) - SURGE_DIP * (vec2<f32>(1.0) - exp(-fract(beats) * 5.0));
    if (r.m1.y <= 1e-3) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

// A jagged line through values dealt at each whole `x`: straight between them, kinked at them.
fn surge_kink(x: f32, seed: u32) -> f32 {
    let i = floor(max(x, 0.0));
    let a = surge_hash(u32(i) * 2654435761u ^ seed);
    let b = surge_hash((u32(i) + 1u) * 2654435761u ^ seed);
    return mix(a, b, x - i) - 0.5;
}

fn surge_seen(in: SurgeOut) -> vec4<f32> {
    // How fast the card crosses the screen, and a pixel's width on it, metres.
    let dx = dpdx(in.at) * 0.5;
    let dy = dpdy(in.at) * 0.5;
    let pixel = max(length(dx), length(dy)) * 2.0 * in.reach * 0.7;
    let r = length(in.at);
    if (r >= 1.0) {
        discard;
    }
    let seed = u32(in.shape.z);
    let tint = in.colour.rgb;
    var light = vec3<f32>(0.0);
    if (in.shape.w > 1.5) {
        // A thrown spark: a mote of light, hot as it leaves and dying as it falls.
        let fade = (1.0 - in.shape.x) * (1.0 - in.shape.x);
        light = mix(tint, vec3<f32>(1.0), 0.5) * exp(-r * r * 5.0) * SURGE_GAIN.z * 1.6 * fade;
    } else if (in.shape.w > 0.5) {
        // The foot's heart: a hot core in a soft halo, trembling.
        let tremble = 0.9 + 0.2 * surge_kink(in.colour.w * 11.0, seed);
        let halo = exp(-r * r * 6.0) - exp(-6.0);
        let core = exp(-r * r * 40.0);
        light = (tint * halo * 0.35 + vec3<f32>(1.0) * core * 0.9) * SURGE_GAIN.z * tremble;
    } else {
        // Its arcs and forks: the distance to each set's nearest, metres, from two reads of the
        // picture (an arc set and a fork set each).
        let q = in.at;
        let ua = vec2<f32>(q.x * in.turns.x - q.y * in.turns.y, q.x * in.turns.y + q.y * in.turns.x);
        let ub = vec2<f32>(q.y * in.turns.z + q.x * in.turns.w, q.y * in.turns.w - q.x * in.turns.z);
        let a = pic_grad(in.slot, ua * 0.5 + 0.5, dx, dy, 3u);
        let b = pic_grad(in.slot, ub * 0.5 + 0.5, dx, dy, 3u);
        let kept = vec4<f32>(a.r, a.g, b.b, b.a);
        let d = (vec4<f32>(1.0) - kept) * (SURGE_KEPT * in.reach);
        // Each core thinner further out, a fork's finer, and never thinner than a pixel, so a
        // far burst does not break up; its glow ends where the picture's distance does.
        let w = (SURGE_CORE.x + SURGE_CORE.y * in.reach) * (1.0 - 0.5 * r)
            * vec4<f32>(1.0, SURGE_FORK.x, 1.0, SURGE_FORK.x);
        let core = max(w, vec4<f32>(pixel));
        let x = d / core;
        let cores = exp(-x * x) * (w / core);
        let glows = exp(-x * (1.6 / SURGE_GLOW)) * kept * kept;
        // Rooted at the hollow heart's edge; a read's arcs and forks strike together.
        let rooted = smoothstep(SURGE_HOLLOW * 0.6, SURGE_HOLLOW * 2.6, r);
        let flash = vec4<f32>(in.flash.x, in.flash.x * SURGE_FORK.y, in.flash.y, in.flash.y * SURGE_FORK.y) * rooted;
        // A faint haze of its light binds them.
        let haze = (exp(-r * r * 3.5) - exp(-3.5)) * SURGE_HAZE * smoothstep(0.0, SURGE_HOLLOW * 2.0, r);
        light = vec3<f32>(1.0) * dot(cores, flash) * SURGE_GAIN.x
            + tint * (dot(glows, flash) + haze) * SURGE_GAIN.y;
    }
    light *= in.shape.y * (1.0 - smoothstep(0.85, 1.0, r));
    // It fades where it meets what stands behind it.
    let px = vec2<i32>(in.clip.xy);
    let dz = textureLoad(g_depth, px, 0);
    if (dz > 0.0) {
        let ndc = vec2<f32>(in.clip.x / frame.params.z * 2.0 - 1.0, 1.0 - in.clip.y / frame.params.w * 2.0);
        let h = frame.inv_view_proj * vec4<f32>(ndc, dz, 1.0);
        let behind = view_depth_at(h.xyz / h.w) - view_depth_at(in.world);
        light *= clamp(behind / SURGE_FADE, 0.0, 1.0);
    }
    return vec4<f32>(additive_light(light, 0.0, in.world), 1.0);
}

@fragment
fn fs_surge(in: SurgeOut) -> SortedOut {
    return sorted_out(surge_seen(in), true);
}

@fragment
fn fs_surge_oit(in: SurgeOut) -> OitOut {
    return oit_out(surge_seen(in), true, in.world);
}
