// Particles: each one its emitter's picture at its frame and scale, turned to the eye as its
// degrade mode turns it, drawn instanced from this frame's particle list (sorted far to near on
// the CPU). Lit as a translucent surface facing the eye, wrapped as a leaf is so its back is not
// black; an additive one adds its light. Each fades where it meets what stands behind it. Smoke
// is drawn as a soft billow of churning noise, lit by the scene as a small cloud is. Ground mist
// is a flattened ball of fog turned to the eye, as thick as the ray's run through it before it
// meets the ground, so grass and stones cut it smoothly. A bed of fire's puffs are churning balls
// of flame, hot while young and cooling to red as they rise and age.

struct Particle {
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    // The material, its turn's mode in the top byte.
    material: u32,
    // 1 - translucency; a creature's light's colour word (`glow::Glow::word`); a fire puff's
    // colour (`particles::fire_word`).
    alpha: f32,
    // Bit 0 (any bit, for what no card draws): in a cell; bit 1: added to what is behind it; bits
    // 2 up: its card's place past the particles (`particles::mark_cards`).
    cell: u32,
    // 1: one sprite standing for a lamp's light; 2: smoke; 3: fire; bits 2-11 its age (of
    // 1023); 4096: mist; bits 13-29 its seed; bit 30 a creature's light, bit 31 its being a star
    // (alone, a lighthouse beacon's part, in its seed's low two bits: `beacons.wgsl`; with both
    // and mist, a spell's sigil, its shape in bits 25-29).
    // Smoke and mist at once: a mote of dust drawn into a portal.
    flags: u32,
}

@group(1) @binding(5) var<storage, read> particles: array<Particle>;

// Where the small cards' corners start: past the most particles (`particles::MAX_PARTICLES`).
const CARDS_AT: u32 = 32768u;

// How deep, metres a unit of scale, a particle fades out into what stands behind it.
const SOFT_DEPTH: f32 = 0.2;
const SMOKE_SOFT_DEPTH: f32 = 0.6;

// Smoke's colour and the most of what is behind it a billow hides.
const SMOKE_ALBEDO: vec3<f32> = vec3<f32>(0.36, 0.37, 0.40);
const SMOKE_OPACITY: f32 = 0.8;
// How far a billow turns over its life, radians, and how fast its noise churns, units a second:
// slow beside its rise, as real smoke's eddies are.
const SMOKE_ROLL: f32 = 0.3;
const SMOKE_CHURN: f32 = 0.05;

// Mist's colour, how thick it is a metre at its heart, and its height over its reach.
const MIST_ALBEDO: vec3<f32> = vec3<f32>(0.8, 0.8, 0.8);
const MIST_DENSITY: f32 = 0.04;
const MIST_HEIGHT: f32 = 0.3;

struct PartOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) alpha: f32,
    // Bit 0: in a cell; bit 1: added.
    @location(4) @interpolate(flat) cell: u32,
    @location(5) @interpolate(flat) size: f32,
    @location(6) @interpolate(flat) flags: u32,
    @location(7) @interpolate(flat) center: vec3<f32>,
    // A creature's light's colour and strength.
    @location(8) @interpolate(flat) glow: vec4<f32>,
    // Better lighting's light, worked out at four points of a particle's card (`lit_once`) and
    // blended across it: a smoke billow's from
    // +x, -x, +y, -y, +z and -z; any other blended picture's in the first two, what it adds
    // whatever its colour and its light a unit of colour. Unused where `lit.w` is zero.
    @location(9) @interpolate(flat) lit: vec4<f32>,
    @location(10) l0: vec3<f32>,
    @location(11) l1: vec3<f32>,
    @location(12) l2: vec3<f32>,
    @location(13) l3: vec3<f32>,
    @location(14) l4: vec3<f32>,
    // w: one for a picture as large as the sky (a sky dome), drawn as the sky is, with no air.
    @location(15) l5: vec4<f32>,
}

// A blended particle's light from the sun's shadow, the lamps and the probes changes little
// across its card, so better lighting works it out at four points of the card and its pixels
// only blend it: lighting every pixel of a cloud of overlapping cards cost tens of milliseconds a frame.
fn lit_once(p: Particle, at: vec3<f32>, out: ptr<function, PartOut>) {
    (*out).lit = vec4<f32>(0.0);
    let mote = (p.flags & MOTE) == MOTE;
    let fire = (p.flags & 3u) == 3u;
    if (!has(F_PHYSICAL) || !has(F_PARTICLES_ONCE) || mote || fire || (p.flags & 4096u) != 0u || (p.flags >> 30u) != 0u) {
        return;
    }
    let smoke = (p.flags & 2u) != 0u;
    let m = materials[p.material & 0xFFFFFFu];
    if (!smoke && (m.flags & M_ADDITIVE) != 0u) {
        return;
    }
    let c = frame.view_proj * vec4<f32>(at, 1.0);
    let px = (c.xy / max(c.w, 1e-6) * vec2<f32>(0.5, -0.5) + 0.5) * frame.params.zw;
    let v = normalize(frame.camera.xyz - at);
    let bits = G_FOLIAGE | select(0u, G_INDOOR, (p.cell & 1u) != 0u);
    if (smoke) {
        (*out).lit = vec4<f32>(2.0, 0.0, 0.0, 0.0);
        (*out).l0 = forward_light(SMOKE_ALBEDO, at, vec3<f32>(1.0, 0.0, 0.0), v, 1.0, 0.0, 0.0, bits, px);
        (*out).l1 = forward_light(SMOKE_ALBEDO, at, vec3<f32>(-1.0, 0.0, 0.0), v, 1.0, 0.0, 0.0, bits, px);
        (*out).l2 = forward_light(SMOKE_ALBEDO, at, vec3<f32>(0.0, 1.0, 0.0), v, 1.0, 0.0, 0.0, bits, px);
        (*out).l3 = forward_light(SMOKE_ALBEDO, at, vec3<f32>(0.0, -1.0, 0.0), v, 1.0, 0.0, 0.0, bits, px);
        (*out).l4 = forward_light(SMOKE_ALBEDO, at, vec3<f32>(0.0, 0.0, 1.0), v, 1.0, 0.0, 0.0, bits, px);
        (*out).l5 = vec4<f32>(forward_light(SMOKE_ALBEDO, at, vec3<f32>(0.0, 0.0, -1.0), v, 1.0, 0.0, 0.0, bits, px), (*out).l5.w);
        return;
    }
    (*out).lit = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    // Black and white take the same light: it is looked up once.
    let r = forward_reaching(vec3<f32>(0.04), at, v, v, 0.9, bits, px);
    let none = forward_shaded(vec3<f32>(0.0), v, v, 0.9, 0.0, 0.0, bits, r);
    (*out).l0 = none;
    (*out).l1 = forward_shaded(vec3<f32>(1.0), v, v, 0.9, 0.0, 0.0, bits, r) - none;
}

// A smoke billow's light at normal `n`, from its six sides' light.
fn smoke_light_at(in: PartOut, n: vec3<f32>) -> vec3<f32> {
    let w = n * n;
    return w.x * select(in.l1, in.l0, n.x > 0.0) + w.y * select(in.l3, in.l2, n.y > 0.0)
        + w.z * select(in.l5.xyz, in.l4, n.z > 0.0);
}

// A creature's light (`glow.rs`), a ball's and a star's: how bright its core is beside its halo
// and how tight beside its picture's spread, and how strong its halo is; how much of its heart is
// whitened; a star's rays' thinness and strength.
const GLOW_BALL: vec3<f32> = vec3<f32>(1.6, 0.4, 1.0);
const GLOW_STAR: vec3<f32> = vec3<f32>(3.0, 0.3, 0.8);
const GLOW_WHITE: f32 = 0.5;
// The strengths over which a picture's heart grows from a haze to a hot core.
const GLOW_FAINT: vec2<f32> = vec2<f32>(0.05, 0.4);
const GLOW_RAY_THIN: f32 = 60.0;
const GLOW_RAY: f32 = 1.0;
// How bright a creature's light shows over its picture's heart, and how much it dims as it ages
// (one retail never fades comes at age 0: `glow::even`).
const GLOW_GAIN: f32 = 1.4;
const GLOW_AGE_DIM: f32 = 0.5;

// A fire puff: its hottest heart's brightness, in multiples of white on screen; how fast flame
// climbs through it and churns, its noise's units a second.
const FIRE_GAIN: f32 = 0.6;
const FIRE_RISE: f32 = 1.4;
const FIRE_CHURN: f32 = 0.6;
// How much cooler a puff burns a unit of its scale.
const FIRE_COOL: f32 = 0.3;
// Retail's fire puff's colour (its picture's mean, linear, brightest one): fire of this colour
// takes the ramp as it is.
const FIRE_PUFF_TINT: vec3<f32> = vec3<f32>(1.0, 0.22, 0.058);

// A lamp's light sprite: its picture's brightness in firelight, at this share.
const LIGHT_SPRITE: vec3<f32> = vec3<f32>(1.0, 0.5, 0.2);
const LIGHT_SPRITE_GAIN: f32 = 1.0;
// A magic lamp's halo (a blue or purple light sprite): its share of its picture, so the night's
// lifted toe shows it as faint as retail does.
const MAGIC_HALO: f32 = 0.5;

// A mote of dust drawn into a portal (`gates.rs`): the purple it turns as it enters, how bright,
// and how much brighter as it crosses; the sun it scatters; the fewest pixels across it is drawn,
// and how strong it is (spread over its pixels and its streak).
const MOTE: u32 = 4098u;
const MOTE_PURPLE: vec3<f32> = vec3<f32>(0.42, 0.08, 1.0);
const MOTE_GLOW: f32 = 3.0;
const MOTE_FLARE: f32 = 2.5;
// How much of the sun it scatters, and how much of that ahead.
const MOTE_SCATTER: f32 = 0.4;
const MOTE_FORWARD: f32 = 0.6;
const MOTE_PIXELS: f32 = 2.5;
// How far a picture reaches from its particle, metres, past which it is as large as the sky (the
// Graveyard's domes, a kilometre high) and is drawn as the sky is, with no fog or air before it.
const SKY_SIZED: f32 = 500.0;
// Where a soft-edged picture's card begins to fade out at its rim, from its middle to its edge.
const PICTURE_EDGE: f32 = 0.85;
// A veil of mist's mark (`particles::VEIL_FLAG`).
const VEIL: u32 = 0x20000000u;

// A veil's picture added as retail adds it, never raised as a flame's light is in the dark: a
// grey mist many deep would whiten.
fn veil_light(c: vec3<f32>, emissive: f32, world: vec3<f32>) -> vec3<f32> {
    let lit = c * (1.0 + emissive) * (1.0 - fog_amount(distance(world.xy, frame.camera.xy)));
    if (has(F_PHYSICAL)) {
        return lit;
    }
    return min(lit * pre_exposure(), vec3<f32>(HDR_MOST));
}
const MOTE_STRENGTH: f32 = 1.5;

@vertex
fn vs_particle(v: VsIn, @builtin(instance_index) i: u32) -> PartOut {
    return particle_corner(v.position, v.uv, i);
}

// A particle on a small card, whose corners stand in the particles' buffer: particles on any of
// them are one draw (`particles::Particles::keep_corners`).
@vertex
fn vs_card(@builtin(vertex_index) k: u32, @builtin(instance_index) i: u32) -> PartOut {
    let three = particles[CARDS_AT + (particles[i].cell >> 2u) * 2u + k / 3u];
    var row = three.m0;
    var v = bitcast<f32>(three.material);
    if (k % 3u == 1u) {
        row = three.m1;
        v = three.alpha;
    } else if (k % 3u == 2u) {
        row = three.m2;
        v = bitcast<f32>(three.cell);
    }
    return particle_corner(row.xyz, vec2<f32>(row.w, v), i);
}

fn particle_corner(position: vec3<f32>, uv: vec2<f32>, i: u32) -> PartOut {
    let p = particles[i];
    let m = billboard(array<vec4<f32>, 3>(p.m0, p.m1, p.m2), (p.material >> 24u) & 0x7Fu);
    var world = xform(m[0], m[1], m[2], position);
    let center = vec3<f32>(p.m0.w, p.m1.w, p.m2.w);
    let beam = is_beam(p.flags);
    let mote = (p.flags & MOTE) == MOTE && !beam;
    var thinned = 1.0;
    var rod = vec4<f32>(0.0);
    if (beam) {
        world = beam_tube(center, normalize(vec3<f32>(p.m0.x, p.m1.x, p.m2.x)), world, &rod);
    } else if (mote) {
        // Never under a pixel or two across, its strength spread over them.
        let r = length(p.m0.xyz);
        let px = distance(center, frame.camera.xyz) * 1.2 / max(frame.params.w, 1.0);
        let grown = max(r, px * MOTE_PIXELS * 0.5);
        let streak = vec3<f32>(p.m1.y, p.m2.z, p.m2.x);
        let long = grown + length(streak) * 0.5;
        thinned = min(MOTE_STRENGTH * r * r / (grown * sqrt(grown * long)), 1.0);
        world = mote_card(center, grown, streak, uv);
    } else if ((p.flags & 4096u) != 0u && !is_shard(p.flags) && !is_sigil(p.flags)) {
        world = mist_card(center, length(p.m0.xyz), uv);
    } else if ((p.flags >> 30u) == 2u) {
        world = beacon_card(p, world, uv);
    }
    var out: PartOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.uv = uv;
    // Its material, and bit 31: its card fades out toward its edge (`particles::Sprite::soft`).
    out.material = p.material & 0x80FFFFFFu;
    out.alpha = p.alpha;
    out.glow = vec4<f32>(0.0);
    if (mote) {
        // Its look's word: its dust's colour, how purple it is and how much of it shows.
        let w = bitcast<u32>(p.alpha);
        out.alpha = f32(w & 255u) / 255.0 * thinned;
        let g = vec3<f32>(f32(w >> 28u), f32((w >> 24u) & 15u), f32((w >> 20u) & 15u)) / 15.0;
        out.glow = vec4<f32>(pow(g, vec3<f32>(2.2)), f32((w >> 8u) & 255u) / 255.0);
    } else if (((p.flags >> 30u) & 1u) != 0u) {
        let w = bitcast<u32>(p.alpha);
        out.alpha = f32(w & 255u) / 255.0;
        let g = vec3<f32>(f32(w >> 28u), f32((w >> 24u) & 15u), f32((w >> 20u) & 15u)) / 15.0;
        // Strength in the whole part, spread in the fraction.
        out.glow = vec4<f32>(pow(g, vec3<f32>(2.2)),
                             floor(f32((w >> 8u) & 255u) / 255.0 * 254.0) + f32((w >> 16u) & 15u) / 15.0 * 0.999);
    }
    if (beam) {
        out.glow = rod;
    }
    if (is_shard(p.flags)) {
        // Its way out, which it is lit by.
        out.glow = vec4<f32>(normalize(vec3<f32>(p.m0.y, p.m1.y, p.m2.y)), 0.0);
    }
    out.cell = p.cell & 3u;
    out.size = length(p.m0.xyz);
    out.flags = p.flags;
    out.center = center;
    // Halfway to each corner: within the round of a card's picture, and still its light's lean.
    out.l5 = vec4<f32>(0.0, 0.0, 0.0, select(0.0, 1.0, distance(world, center) > SKY_SIZED));
    lit_once(p, mix(center, world, 0.5), &out);
    return out;
}

// A corner of the card round a mote of reach `r` at `c`, turned to the eye and drawn out behind
// it along its `streak`.
fn mote_card(c: vec3<f32>, r: f32, streak: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let to_eye = normalize(frame.camera.xyz - c);
    let flat = streak - to_eye * dot(streak, to_eye);
    let len = length(flat);
    var along = normalize(cross(vec3<f32>(0.0, 0.0, 1.0), to_eye) + vec3<f32>(1e-4, 0.0, 0.0));
    if (len > r * 0.1) {
        along = flat / len;
    }
    let side = cross(to_eye, along);
    return c - flat * 0.5 + along * (uv.x * 2.0 - 1.0) * (r + len * 0.5) + side * (1.0 - uv.y * 2.0) * r;
}

// A mote of dust: a soft round speck lit as the dust it is, glowing purple as it enters.
fn mote_seen(in: PartOut, soft: f32) -> Seen {
    let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let r2 = dot(q, q);
    if (r2 >= 1.0) {
        discard;
    }
    let dir = normalize(in.world - frame.camera.xyz);
    let indoor = (in.cell & 1u) != 0u;
    let bits = G_FOLIAGE | select(0u, G_INDOOR, indoor);
    // Dust scatters the sun ahead of it: it glints as the eye looks toward the light.
    let l = frame.sun_dir.xyz;
    var sun = frame.sun_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
    }
    var sun_vis = select(1.0, 0.0, indoor);
    if (!indoor && has(F_SHADOWS)) {
        sun_vis = sun_shadow(in.world, l, view_depth_at(in.world), in.clip.xy);
    }
    let scatter = in.glow.rgb * sun * sun_vis * smokes_phase(dot(dir, l), MOTE_FORWARD) * MOTE_SCATTER;
    let lit = through_air(forward_light(in.glow.rgb, in.world, -dir, -dir, 0.9, 0.0, 0.0, bits, in.clip.xy)
                          + scatter, in.world, dir, indoor);
    // Brightest as it crosses into the portal.
    let k = in.glow.a;
    let glow = additive_light(MOTE_PURPLE * MOTE_GLOW * (1.0 + MOTE_FLARE * 4.0 * k * (1.0 - k)), 0.0, in.world);
    var out: Seen;
    out.additive = false;
    out.colour = vec4<f32>(mix(lit, glow, in.glow.a), clamp(in.alpha, 0.0, 1.0) * (1.0 - r2 * r2) * soft);
    return out;
}

// A corner of the card covering a mist ball of reach `r` at `c`: turned to the eye and drawn on
// the ball's near side, so the ground in front of its heart does not hide it.
fn mist_card(c: vec3<f32>, r: f32, uv: vec2<f32>) -> vec3<f32> {
    let to = c - frame.camera.xyz;
    let d = max(length(to), 1e-3);
    let v = to / d;
    let right = normalize(cross(v, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 0.0, 0.0));
    let up = cross(right, v);
    let near = max(d - r, 0.3);
    var half = near * 4.0;
    if (d > r * 1.05) {
        half = min(r * near / sqrt(d * d - r * r) * 1.05, half);
    }
    let q = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    return frame.camera.xyz + v * near + (right * q.x + up * q.y) * half;
}

fn smoke_hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn smoke_value(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(smoke_hash(i), smoke_hash(i + vec3<f32>(1.0, 0.0, 0.0)), u.x),
                mix(smoke_hash(i + vec3<f32>(0.0, 1.0, 0.0)), smoke_hash(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(smoke_hash(i + vec3<f32>(0.0, 0.0, 1.0)), smoke_hash(i + vec3<f32>(1.0, 0.0, 1.0)), u.x),
                mix(smoke_hash(i + vec3<f32>(0.0, 1.0, 1.0)), smoke_hash(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

fn smoke_fbm(p: vec3<f32>) -> f32 {
    var q = p;
    var sum = 0.0;
    var w = 0.5;
    for (var k = 0; k < 4; k++) {
        sum += w * smoke_value(q);
        q = vec3<f32>(q.y * 1.6 + q.x * 1.2, q.x * 1.6 - q.y * 1.2, q.z * 1.7) + 11.3;
        w *= 0.5;
    }
    return sum / 0.9375;
}

// A smoke billow's thickness at `q` (-1 to 1 across its card), 0 to 1: a ball whose edge the
// churning noise eats into, more as it ages. It rolls with its age and churns with the clock.
fn smoke_density(q: vec2<f32>, age: f32, seed: f32) -> f32 {
    let turn = seed * 0.37 + age * SMOKE_ROLL;
    let cs = vec2<f32>(cos(turn), sin(turn));
    let r = vec2<f32>(q.x * cs.x - q.y * cs.y, q.x * cs.y + q.y * cs.x);
    let z = frame.wind.w * SMOKE_CHURN + fract(seed * 0.0137) * 40.0;
    let p = vec3<f32>(r * 1.7, z);
    let warp = vec2<f32>(smoke_value(p * 0.9 + 3.1), smoke_value(p * 0.9 + 8.7)) - 0.5;
    let n = smoke_fbm(vec3<f32>(r * 2.2 + warp * 0.7, z * 1.3));
    let ball = 1.0 - length(q + warp * 0.3);
    return clamp(ball * 1.45 + (n - 0.5) * 1.35 - 0.1 - 0.3 * age, 0.0, 1.0);
}

// A smoke particle: a billow lit as a small cloud. Its normal is a ball's bent by the churn, so
// each lobe rounds toward the light, and what lies between it and the sun shades it.
fn smoke_seen(in: PartOut, soft: f32) -> Seen {
    let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let age = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let seed = f32(in.flags >> 13u);
    let d = smoke_density(q, age, seed);
    if (d <= 0.0) {
        discard;
    }
    let dir = normalize(in.world - frame.camera.xyz);
    let right = normalize(cross(dir, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 0.0, 0.0));
    let up = cross(right, dir);
    let e = 0.08;
    let g = vec2<f32>(smoke_density(q + vec2<f32>(e, 0.0), age, seed) - d,
                      smoke_density(q + vec2<f32>(0.0, e), age, seed) - d) / e;
    let bulge = sqrt(max(1.0 - dot(q, q), 0.15));
    let n = normalize(right * (q.x - g.x * 0.25) + up * (q.y - g.y * 0.25) - dir * bulge);
    let sun = vec2<f32>(dot(frame.sun_dir.xyz, right), dot(frame.sun_dir.xyz, up));
    let shade = smoke_density(q + sun * 0.3, age, seed);
    let indoor = (in.cell & 1u) != 0u;
    let bits = G_FOLIAGE | select(0u, G_INDOOR, indoor);
    var light = smoke_light_at(in, n);
    if (in.lit.x != 2.0) {
        light = forward_light(SMOKE_ALBEDO, in.world, n, -dir, 1.0, 0.0, 0.0, bits, in.clip.xy);
    }
    let lit = light * mix(1.0, 0.55, shade);
    var out: Seen;
    out.additive = false;
    // It swells into being rather than appearing whole.
    let a = smoothstep(0.0, 1.0, d) * smoothstep(0.0, 0.08, age) * in.alpha * SMOKE_OPACITY * soft;
    out.colour = vec4<f32>(through_air(lit, in.world, dir, indoor), a);
    return out;
}

// Fire's colour at heat `h` (0 to 1), as a torch's flame's: red embers, orange, yellow, a
// white-yellow heart; turned to the hue of a fire of another colour than retail's puff.
fn fire_ramp(h: f32, tint: vec3<f32>) -> vec3<f32> {
    var c = mix(vec3<f32>(0.35, 0.03, 0.0), vec3<f32>(1.0, 0.3, 0.03), smoothstep(0.0, 0.3, h));
    c = mix(c, vec3<f32>(1.0, 0.62, 0.16), smoothstep(0.25, 0.6, h));
    c = mix(c, vec3<f32>(1.0, 0.9, 0.62), smoothstep(0.6, 0.95, h));
    let turn = sqrt(clamp(tint / FIRE_PUFF_TINT, vec3<f32>(0.02), vec3<f32>(50.0)));
    let turned = c * turn / max(turn.r, max(turn.g, turn.b));
    return turned * luma(c) / max(luma(turned), 1e-4);
}

// A fire puff: a ball of flame torn by noise rising through it, hottest at its heart while it is
// young, cooling at its rim, its top and as it ages. Retail adds its picture whole, so its
// translucency does not fade it; it swells in and dies away over its life.
fn fire_seen(in: PartOut, soft: f32) -> Seen {
    let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let age = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let s = fract(f32(in.flags >> 13u) * 0.0137) * 40.0;
    let w = bitcast<u32>(in.alpha);
    let tint = vec3<f32>(f32(w & 255u), f32((w >> 8u) & 255u), f32((w >> 16u) & 255u)) / 255.0;
    let t = frame.sun_light.w;
    let flow = vec3<f32>(q.x * 1.5 + s, q.y * 1.5 - t * FIRE_RISE, t * FIRE_CHURN + s);
    let warp = vec2<f32>(smoke_value(flow + 3.1), smoke_value(flow * 1.3 + 8.7)) - 0.5;
    let n = smoke_fbm(vec3<f32>(q.x * 2.6 + warp.x * 1.2 + s,
                                q.y * 2.0 + warp.y * 1.2 - t * FIRE_RISE * 1.7, t * FIRE_CHURN * 1.5));
    // A ball, rounder below, which the noise draws up into licks.
    let r = length(vec2<f32>(q.x, q.y * select(1.0, 0.75, q.y > 0.0)) + warp * 0.5);
    let edge = 1.0 - smoothstep(0.7, 1.0, max(abs(q.x), abs(q.y)));
    let d = clamp((1.0 - r) * 1.7 + (n - 0.5) * 1.6 - 0.2 - 0.3 * age, 0.0, 1.0) * edge;
    if (d <= 0.0) {
        discard;
    }
    // A large billow burns cooler than a small tongue.
    let heat = clamp(d * (1.0 - 0.8 * age) / (1.0 + FIRE_COOL * in.size) - 0.15 * max(q.y, 0.0), 0.0,
                     1.0);
    let life = smoothstep(0.0, 0.1, age) * (1.0 - smoothstep(0.65, 1.0, age));
    let light = fire_ramp(heat, tint) * smoothstep(0.0, 0.5, d) * (0.35 + 1.3 * heat * heat) * life
        * FIRE_GAIN;
    var out: Seen;
    out.additive = true;
    out.colour = vec4<f32>(light * (1.0 - fog_amount(distance(in.world.xy, frame.camera.xy))), soft);
    return out;
}

// The particle's colour and coverage, and whether it adds its light.
// A bank of ground mist: the fog of a flattened ball the ray runs through before it meets what
// stands behind (its thickness `1 - r^2`, integrated in closed form), stirred by slow noise and
// lit at the middle of the run.
fn mist_seen(in: PartOut) -> Seen {
    let r = in.size;
    let axes = vec3<f32>(r, r, clamp(r * MIST_HEIGHT, 0.4, 2.0));
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let o = (eye - in.center) / axes;
    let dv = dir / axes;
    let a2 = dot(dv, dv);
    let b = dot(o, dv);
    let c = dot(o, o);
    let disc = b * b - a2 * (c - 1.0);
    if (disc <= 0.0) {
        discard;
    }
    let sq = sqrt(disc);
    let t0 = max((-b - sq) / a2, 0.0);
    var t1 = (-b + sq) / a2;
    let d = textureLoad(g_depth, vec2<i32>(in.clip.xy), 0);
    if (d > 0.0) {
        let ndc = vec2<f32>(in.clip.x / frame.params.z * 2.0 - 1.0, 1.0 - in.clip.y / frame.params.w * 2.0);
        let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
        t1 = min(t1, dot(h.xyz / h.w - eye, dir));
    }
    if (t1 <= t0) {
        discard;
    }
    let f0 = t0 - (a2 * t0 * t0 * t0 / 3.0 + b * t0 * t0 + c * t0);
    let f1 = t1 - (a2 * t1 * t1 * t1 / 3.0 + b * t1 * t1 + c * t1);
    let mid = eye + dir * (0.5 * (t0 + t1));
    let t = frame.wind.w;
    let stir = smoke_fbm(mid * 0.22 + vec3<f32>(frame.wind.xy * t * -0.04, t * 0.03));
    let tau = max(f1 - f0, 0.0) * MIST_DENSITY * in.alpha * mix(0.3, 1.5, stir);
    // Its picture's colour, whole, tints it.
    let m = materials[in.material & 0xFFFFFFu];
    var tint = m.base_color.rgb;
    if ((m.flags & M_HAS_BASE) != 0u) {
        tint *= textureSampleLevel(textures[m.tex_base], samp_repeat, vec2<f32>(0.5), 16.0).rgb;
    }
    tint = mix(vec3<f32>(1.0), tint / max(max(tint.r, max(tint.g, tint.b)), 1e-4), 0.4);
    let indoor = (in.cell & 1u) != 0u;
    let bits = G_FOLIAGE | select(0u, G_INDOOR, indoor);
    let lit = forward_light(MIST_ALBEDO * tint, mid, vec3<f32>(0.0, 0.0, 1.0), -dir, 1.0, 0.0, 0.0, bits,
                            in.clip.xy);
    var out: Seen;
    out.additive = false;
    out.colour = vec4<f32>(through_air(lit, mid, dir, indoor), 1.0 - exp(-tau));
    return out;
}

// A creature's light: a core of its picture's colour whitening at its heart, in a soft halo that
// falls away to nothing at its card's edge; a star crossed by two thin rays at its own turn. It is
// as bright as its picture's heart, so a faint haze stays faint.
fn glow_seen(in: PartOut, soft: f32) -> Seen {
    let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let r2 = dot(q, q);
    if (r2 >= 1.0) {
        discard;
    }
    let m = materials[in.material & 0xFFFFFFu];
    let tint = in.glow.rgb;
    let strength = floor(in.glow.a) / 254.0;
    let spread = fract(in.glow.a);
    let star = (in.flags >> 31u) != 0u;
    let k = select(GLOW_BALL, GLOW_STAR, star);
    // A soft ball holding half its light within its picture's spread, faded to nothing at the
    // card's edge; a hot heart a share of that across.
    let width = log(2.0) / max(spread * spread, 0.004);
    let edge = exp(-width);
    let halo = max(exp(-r2 * width) - edge, 0.0) / (1.0 - edge) * k.z;
    // A faint picture is a haze of light, with no hot heart.
    let core = exp(-r2 * width / (k.y * k.y)) * k.x * smoothstep(GLOW_FAINT.x, GLOW_FAINT.y, strength);
    var rays = 0.0;
    if (star) {
        let turn = f32((in.flags >> 13u) & 0x1FFFFu) * 0.000479;
        let cs = vec2<f32>(cos(turn), sin(turn));
        let a = abs(vec2<f32>(q.x * cs.x - q.y * cs.y, q.x * cs.y + q.y * cs.x));
        rays = (exp(-a.y * GLOW_RAY_THIN) * (1.0 - a.x) * (1.0 - a.x)
            + exp(-a.x * GLOW_RAY_THIN) * (1.0 - a.y) * (1.0 - a.y)) * GLOW_RAY;
    }
    let age = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let hot = mix(tint, vec3<f32>(1.0), GLOW_WHITE);
    let light = (tint * (halo + rays) + hot * core) * strength * GLOW_GAIN * (1.0 - GLOW_AGE_DIM * age);
    var out: Seen;
    out.additive = true;
    out.colour = vec4<f32>(additive_light(light, m.emissive.x, in.world), clamp(in.alpha, 0.0, 1.0) * soft);
    return out;
}

// An armour spell's panel (`spell_armor.rs`): light's bit and mist's without smoke's.
const SHARD: u32 = 4097u;
// Its face's colour, lit from above; its sheen as it turns edge-on; its rim's brightness and width
// (of its corners' reach); its white flash.
const SHARD_BODY: f32 = 0.4;
const SHARD_SHEEN: f32 = 0.8;
const SHARD_RIM: f32 = 1.5;
const SHARD_RIM_WIDTH: f32 = 0.11;
const SHARD_FLASH: f32 = 1.2;
// How much deeper its face's shade is than its colour (a power on it).
const SHARD_DEEP: f32 = 2.2;
// How much of what is behind its face and its rim it covers, faintest to most solid.
const SHARD_FACE: vec2<f32> = vec2<f32>(0.1, 0.8);
const SHARD_EDGE: vec2<f32> = vec2<f32>(0.45, 1.0);

fn max_of(v: vec3<f32>) -> f32 {
    return max(v.x, max(v.y, v.z));
}

fn is_shard(flags: u32) -> bool {
    return (flags & 4099u) == SHARD && (flags >> 30u) == 0u;
}

// An armour spell's panel: a flat triangle in its colour (its alpha's word), brighter at its rim
// and as it turns edge-on, flashing white as it lands; whole, or the half on either side of the
// line from its point to its base's middle. Laid over what is behind it as solid as its spell's
// level. Its card is as wide as its base and as tall as its point, which leans with the card.
fn shard_seen(in: PartOut) -> Seen {
    let w = bitcast<u32>(in.alpha);
    let tint = pow(vec3<f32>(f32(w >> 28u), f32((w >> 24u) & 15u), f32((w >> 20u) & 15u)) / 15.0, vec3<f32>(2.2));
    // Its face in a deeper shade of its colour, so it stays that colour as it brightens: as bright
    // as its colour, a grey left grey and a hue deepened by how strong it is.
    let top = max(max_of(tint), 1e-4);
    let hue = 1.0 - min(tint.x, min(tint.y, tint.z)) / top;
    let deep = pow(tint / top, vec3<f32>(mix(1.0, SHARD_DEEP, hue))) * top;
    let solid = f32((w >> 16u) & 15u) / 15.0;
    let flash = f32((w >> 8u) & 255u) / 255.0;
    let shows = f32(w & 255u) / 255.0;
    let shape = (in.flags >> 13u) & 3u;
    // Its base along its card's foot, its point at the middle of its top.
    let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    var edge = min(q.y + 1.0, min(2.0 * (q.x + 1.0) - (q.y + 1.0), 2.0 * (1.0 - q.x) - (q.y + 1.0)) * 0.4472136);
    if (shape != 0u) {
        edge = min(edge, q.x * select(-1.0, 1.0, shape == 2u));
    }
    var out: Seen;
    out.additive = false;
    if (edge <= 0.0) {
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let n = in.glow.xyz;
    let v = normalize(frame.camera.xyz - in.world);
    // Edge-on it is a line: its sheen and rim go before it thins to one.
    let facing = min(abs(dot(n, v)), 1.0);
    let edge_on = smoothstep(0.03, 0.2, facing);
    let sheen = pow(1.0 - facing, 3.0) * edge_on;
    let key = 0.7 + 0.3 * n.z;
    let rim = (1.0 - smoothstep(0.0, SHARD_RIM_WIDTH, edge)) * edge_on;
    let face = deep * (SHARD_BODY * key + SHARD_SHEEN * sheen);
    let light = mix(face, deep * SHARD_RIM, rim) + vec3<f32>(flash * SHARD_FLASH * (0.3 + rim));
    let cover = mix(mix(SHARD_FACE.x, SHARD_FACE.y, solid), mix(SHARD_EDGE.x, SHARD_EDGE.y, solid), rim);
    out.colour = vec4<f32>(additive_light(light, 0.0, in.world), clamp(max(cover, flash * 0.6) * shows, 0.0, 1.0));
    return out;
}

// A vital or weapon aura spell's spark (`spell_sigil.rs`): a creature's light's bit, a star's and
// mist's at once (never smoke's), its shape in its seed's top five bits.
const SIGIL: u32 = 0xC0001000u;
// How far its shape reaches over its card's half width; its rim's width and its halo's falloff,
// in its shape's units; how bright its body, rim and halo are; how far its rim whitens; how much of
// what is behind its body and its halo it covers, so its colour holds over a light ground.
const SIGIL_SIZE: f32 = 0.6;
const SIGIL_RIM: f32 = 0.14;
const SIGIL_FALL: f32 = 4.5;
const SIGIL_BODY: f32 = 1.2;
const SIGIL_EDGE: f32 = 1.8;
const SIGIL_HALO: f32 = 0.6;
const SIGIL_WHITE: f32 = 0.2;
const SIGIL_COVER: vec2<f32> = vec2<f32>(0.8, 0.3);
const SIGIL_PI: f32 = 3.14159265;
// A sigil of its own picture (`spell_marks.rs`): its shape's code; how bright its picture must be
// to be inside it and to whiten as its rim; how blurred a level its halo is read from.
const SIGIL_PICTURE: u32 = 15u;
// The void's wisp: its code; how far its tail curls and how fast it sways; how soft its edge is;
// how much of what is behind its body and its shadow it swallows; how bright its violet fringe.
const SIGIL_VOID: u32 = 8u;
const SIGIL_VOID_CURL: f32 = 0.35;
const SIGIL_VOID_SWAY: f32 = 5.0;
const SIGIL_VOID_SOFT: f32 = 0.3;
const SIGIL_VOID_COVER: vec2<f32> = vec2<f32>(0.92, 0.35);
const SIGIL_VOID_FRINGE: f32 = 0.12;
const SIGIL_PICTURE_IN: vec2<f32> = vec2<f32>(0.08, 0.35);
const SIGIL_PICTURE_RIM: vec2<f32> = vec2<f32>(0.35, 0.8);
const SIGIL_PICTURE_BLUR: f32 = 3.0;

fn is_sigil(flags: u32) -> bool {
    return (flags & 0xC0001002u) == SIGIL;
}

fn sigil_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    return length(pa - ba * clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0));
}

fn sigil_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = abs(p) - b;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

// An even triangle's signed distance, a point up, its middle at the card's.
fn sigil_triangle(q: vec2<f32>) -> f32 {
    let k = 1.732050808;
    let r = 0.9;
    var p = vec2<f32>(abs(q.x) - r, q.y + 0.26 + r / k);
    if (p.x + k * p.y > 0.0) {
        p = vec2<f32>(p.x - k * p.y, -k * p.x - p.y) / 2.0;
    }
    p.x -= clamp(p.x, -2.0 * r, 0.0);
    return -length(p) * sign(p.y);
}

// A drop's signed distance, round below and pointed above.
fn sigil_drop(q: vec2<f32>) -> f32 {
    let p = vec2<f32>(abs(q.x), q.y + 0.4);
    let r1 = 0.55;
    let r2 = 0.03;
    let h = 1.3;
    let b = (r1 - r2) / h;
    let a = sqrt(1.0 - b * b);
    let k = dot(p, vec2<f32>(-b, a));
    if (k < 0.0) {
        return length(p) - r1;
    }
    if (k > a * h) {
        return length(p - vec2<f32>(0.0, h)) - r2;
    }
    return dot(p, vec2<f32>(a, b)) - r1;
}

// An upright triangle's signed distance, its tip at the origin and its base `t.y` below it,
// `t.x` either side.
fn sigil_tri(p0: vec2<f32>, t: vec2<f32>) -> f32 {
    let p = vec2<f32>(abs(p0.x), p0.y);
    let a = p - t * clamp(dot(p, t) / dot(t, t), 0.0, 1.0);
    let b = p - t * vec2<f32>(clamp(p.x / t.x, 0.0, 1.0), 1.0);
    let s = -sign(t.y);
    let d = min(vec2<f32>(dot(a, a), s * (p.x * t.y - p.y * t.x)), vec2<f32>(dot(b, b), s * (p.y - t.y)));
    return -sqrt(d.x) * sign(d.y);
}

// Each sigil's signed distance (negative inside) at `q`, its shape spanning about -1 to 1.
fn sigil_distance(q: vec2<f32>, shape: u32) -> f32 {
    switch shape {
        // A heart, its lobes up, a little smaller than the other signs.
        case 0u: {
            let k = 0.8;
            var p = q * k + vec2<f32>(0.0, 0.5);
            p.x = abs(p.x);
            if (p.y + p.x > 1.0) {
                return (length(p - vec2<f32>(0.25, 0.75)) - 0.35355) / k;
            }
            let a = p - vec2<f32>(0.0, 1.0);
            let b = p - 0.5 * max(p.x + p.y, 0.0);
            return sqrt(min(dot(a, a), dot(b, b))) * sign(p.x - p.y) / k;
        }
        // A drop, round below and pointed above.
        case 1u: {
            return sigil_drop(q);
        }
        // A shield, flat above and pointed below.
        case 2u: {
            let top = sigil_box(q - vec2<f32>(0.0, 0.05), vec2<f32>(0.75, 0.75));
            let sides = max(length(q - vec2<f32>(-0.85, 0.6)), length(q - vec2<f32>(0.85, 0.6))) - 1.5;
            return max(top, sides);
        }
        // Two chevrons pointing up.
        case 3u: {
            let p = vec2<f32>(abs(q.x), q.y);
            let a = sigil_segment(p - vec2<f32>(0.0, 0.35), vec2<f32>(0.0, 0.3), vec2<f32>(0.7, -0.3));
            let b = sigil_segment(p - vec2<f32>(0.0, -0.35), vec2<f32>(0.0, 0.3), vec2<f32>(0.7, -0.3));
            return min(a, b) - 0.13;
        }
        // A star of eight sharp points.
        case 4u: {
            let n = 8.0;
            let an = SIGIL_PI / n;
            let en = SIGIL_PI / 3.0;
            let acs = vec2<f32>(cos(an), sin(an));
            let ecs = vec2<f32>(cos(en), sin(en));
            let t = atan2(q.x, q.y);
            let bn = t - 2.0 * an * floor(t / (2.0 * an)) - an;
            var p = length(q) * vec2<f32>(cos(bn), abs(sin(bn)));
            p -= 0.95 * acs;
            p += ecs * clamp(-dot(p, ecs), 0.0, 0.95 * acs.y / ecs.y);
            return length(p) * sign(p.x);
        }
        // A snowflake: six arms, each with two branches.
        case 5u: {
            let w = SIGIL_PI / 3.0;
            let t = atan2(q.y, q.x) + 0.5 * w;
            let a = t - w * floor(t / w) - 0.5 * w;
            let p = length(q) * vec2<f32>(cos(a), abs(sin(a)));
            let arm = sigil_segment(p, vec2<f32>(0.0), vec2<f32>(0.95, 0.0));
            let branch = sigil_segment(p, vec2<f32>(0.5, 0.0), vec2<f32>(0.74, 0.24));
            return min(arm, branch) - 0.08;
        }
        // A circle.
        case 6u: {
            return length(q) - 0.75;
        }
        // A diamond, taller than wide.
        case 7u: {
            let b = vec2<f32>(0.7, 1.0);
            let p = abs(q);
            let e = b - 2.0 * p;
            let h = clamp((e.x * b.x - e.y * b.y) / dot(b, b), -1.0, 1.0);
            let d = length(p - 0.5 * b * vec2<f32>(1.0 - h, 1.0 + h));
            return d * sign(p.x * b.y + p.y * b.x - b.x * b.y);
        }
        // A flame: a tall tongue between two short ones.
        case 9u: {
            let main = sigil_drop(vec2<f32>(q.x * 1.15, q.y * 0.95 + 0.05)) / 1.15;
            let side = vec2<f32>(abs(q.x) - 0.42, q.y + 0.25) * 1.7;
            return min(main, sigil_drop(side) / 1.7);
        }
        // A lightning bolt.
        case 10u: {
            let a = sigil_segment(q, vec2<f32>(0.3, 0.95), vec2<f32>(-0.22, 0.05));
            let b = sigil_segment(q, vec2<f32>(-0.22, 0.05), vec2<f32>(0.22, 0.05));
            let c = sigil_segment(q, vec2<f32>(0.22, 0.05), vec2<f32>(-0.3, -0.95));
            return min(a, min(b, c)) - 0.12;
        }
        // Bubbles: three of them, rising.
        case 11u: {
            let a = length(q - vec2<f32>(-0.3, -0.35)) - 0.4;
            let b = length(q - vec2<f32>(0.38, 0.02)) - 0.3;
            let c = length(q - vec2<f32>(-0.08, 0.6)) - 0.22;
            return min(a, min(b, c));
        }
        // An arrowhead on its shaft, pointing up.
        case 12u: {
            let head = sigil_tri(vec2<f32>(q.x, 0.95 - q.y), vec2<f32>(0.55, 0.95));
            let shaft = sigil_segment(q, vec2<f32>(0.0, 0.0), vec2<f32>(0.0, -0.95)) - 0.1;
            return min(head, shaft);
        }
        // A blade, point up, with its guard, grip and pommel.
        case 13u: {
            let blade = sigil_tri(vec2<f32>(q.x, 0.98 - q.y), vec2<f32>(0.2, 1.2));
            let guard = sigil_box(q - vec2<f32>(0.0, -0.28), vec2<f32>(0.42, 0.06));
            let grip = sigil_segment(q, vec2<f32>(0.0, -0.3), vec2<f32>(0.0, -0.78)) - 0.07;
            let pommel = length(q - vec2<f32>(0.0, -0.86)) - 0.11;
            return min(min(blade, guard), min(grip, pommel));
        }
        // A hammer: its head across its handle's top.
        case 14u: {
            let head = sigil_box(q - vec2<f32>(0.0, 0.55), vec2<f32>(0.62, 0.24)) - 0.04;
            let handle = sigil_segment(q, vec2<f32>(0.0, 0.3), vec2<f32>(0.0, -0.95)) - 0.1;
            return min(head, handle);
        }
        // A triangular plate, a point up, as the armour spells' are.
        case 16u: {
            return sigil_triangle(q);
        }
        // That plate cracked through.
        case 17u: {
            let a = sigil_segment(q, vec2<f32>(0.05, 1.0), vec2<f32>(-0.15, 0.35));
            let b = sigil_segment(q, vec2<f32>(-0.15, 0.35), vec2<f32>(0.18, -0.15));
            let c = sigil_segment(q, vec2<f32>(0.18, -0.15), vec2<f32>(-0.05, -1.0));
            let crack = min(a, min(b, c)) - 0.13;
            return max(sigil_triangle(q), -crack);
        }
        default: {
            return 1.0;
        }
    }
}

// A void spell's wisp: a drop of shadow whose tail curls and sways with its seed and age,
// swallowing the light behind it, a faint violet at its edge.
fn void_seen(in: PartOut, c: vec2<f32>, r: f32, soft: f32) -> Seen {
    if (r >= 1.0) {
        discard;
    }
    let age = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let phase = f32((in.flags >> 13u) & 0xFFFu) * 0.00153 + age * SIGIL_VOID_SWAY;
    var q = c / SIGIL_SIZE;
    q.x += sin(q.y * 2.2 + phase) * SIGIL_VOID_CURL * (q.y + 1.0) * 0.5;
    let d = sigil_distance(q, 1u);
    let body = 1.0 - smoothstep(-SIGIL_VOID_SOFT, 0.05, d);
    let shadow = exp(-max(d, 0.0) * SIGIL_FALL) * (1.0 - smoothstep(0.6, 1.0, r));
    let fringe = body * (1.0 - body) * 4.0;
    let strength = floor(in.glow.a) / 254.0;
    let light = in.glow.rgb * fringe * SIGIL_VOID_FRINGE * strength;
    let cover = clamp(body * SIGIL_VOID_COVER.x + shadow * (1.0 - body) * SIGIL_VOID_COVER.y, 0.0, 1.0);
    var out: Seen;
    out.additive = false;
    out.colour = vec4<f32>(additive_light(light / max(cover, 1e-3), 0.0, in.world),
                           cover * clamp(in.alpha, 0.0, 1.0) * soft);
    return out;
}

// A spell's spark as a sigil of light: its shape glowing in its colour, its rim whitening, in a
// halo fading to nothing at its card's edge. As bright as its light's word says; laid over what
// is behind it, covering it as much as its body and halo are.
fn sigil_seen(in: PartOut, soft: f32) -> Seen {
    let c = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let r = length(c);
    let shape = (in.flags >> 25u) & 31u;
    if (shape == SIGIL_VOID) {
        return void_seen(in, c, r, soft);
    }
    var inside = 0.0;
    var rim = 0.0;
    var halo = 0.0;
    if (shape == SIGIL_PICTURE) {
        // Its picture's bright strokes over black: their body, their hot middles, their blur.
        let m = materials[in.material & 0xFFFFFFu];
        let p = textureSampleGrad(textures[m.tex_base], samp_repeat, in.uv, dpdx(in.uv) * mip_scale(), dpdy(in.uv) * mip_scale()).rgb;
        let b = textureSampleLevel(textures[m.tex_base], samp_repeat, in.uv, SIGIL_PICTURE_BLUR).rgb;
        let q = abs(c);
        let edge = 1.0 - smoothstep(0.85, 1.0, max(q.x, q.y));
        inside = smoothstep(SIGIL_PICTURE_IN.x, SIGIL_PICTURE_IN.y, max(p.r, max(p.g, p.b)));
        rim = inside * smoothstep(SIGIL_PICTURE_RIM.x, SIGIL_PICTURE_RIM.y, p.g);
        halo = smoothstep(0.0, SIGIL_PICTURE_IN.y, max(b.r, max(b.g, b.b))) * edge;
    } else {
        if (r >= 1.0) {
            discard;
        }
        let d = sigil_distance(c / SIGIL_SIZE, shape);
        let aa = max(fwidth(d), 1e-4);
        inside = 1.0 - smoothstep(-aa, aa, d);
        rim = inside * (1.0 - smoothstep(0.0, SIGIL_RIM, -d));
        halo = exp(-max(d, 0.0) * SIGIL_FALL) * (1.0 - smoothstep(0.6, 1.0, r));
    }
    let tint = in.glow.rgb;
    let strength = floor(in.glow.a) / 254.0;
    let age = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let hot = mix(tint, vec3<f32>(1.0), SIGIL_WHITE);
    let light = (tint * (inside * SIGIL_BODY + halo * SIGIL_HALO) + hot * rim * SIGIL_EDGE)
        * strength * (1.0 - GLOW_AGE_DIM * age);
    let cover = clamp(inside * SIGIL_COVER.x + halo * (1.0 - inside) * SIGIL_COVER.y, 0.0, 1.0);
    var out: Seen;
    out.additive = false;
    out.colour = vec4<f32>(additive_light(light / max(cover, 1e-3), 0.0, in.world),
                           cover * clamp(in.alpha, 0.0, 1.0) * soft);
    return out;
}

fn particle_seen(in: PartOut, front: bool) -> Seen {
    if (is_beam(in.flags)) {
        return beam_seen(in, front);
    }
    if (is_shard(in.flags)) {
        return shard_seen(in);
    }
    let mote = (in.flags & MOTE) == MOTE;
    if ((in.flags & 4096u) != 0u && !mote && !is_sigil(in.flags)) {
        return mist_seen(in);
    }
    let smoke = (in.flags & 2u) != 0u;
    let m = materials[in.material & 0xFFFFFFu];
    var c = m.base_color;
    if ((m.flags & M_HAS_BASE) != 0u) {
        c *= textureSampleGrad(textures[m.tex_base], samp_repeat, in.uv, dpdx(in.uv) * mip_scale(), dpdy(in.uv) * mip_scale());
    }
    // A shadow's eyes carry their glow above one (`particles::EYE_GLOW`).
    let glow = max(in.alpha, 1.0);
    var a = c.a * min(in.alpha, 1.0);
    // Retail adds a plain additive picture whole (`ONE / ONE`): its translucency does not fade it.
    if ((m.flags & (M_ADDITIVE | M_ALPHA)) == M_ADDITIVE) {
        a = 1.0;
    }
    let px = vec2<i32>(in.clip.xy);
    let d = textureLoad(g_depth, px, 0);
    var soft = 1.0;
    if (d > 0.0) {
        let ndc = vec2<f32>(in.clip.x / frame.params.z * 2.0 - 1.0, 1.0 - in.clip.y / frame.params.w * 2.0);
        let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
        let behind = view_depth_at(h.xyz / h.w) - view_depth_at(in.world);
        let reach = select(SOFT_DEPTH, SMOKE_SOFT_DEPTH, smoke) * in.size;
        soft = clamp(behind / max(reach, 0.02), 0.0, 1.0);
    }
    if ((in.flags & 3u) == 3u) {
        return fire_seen(in, soft);
    }
    if (mote) {
        return mote_seen(in, soft);
    }
    if ((in.flags >> 30u) == 2u) {
        return beacon_seen(in, c, a, soft);
    }
    if (smoke) {
        return smoke_seen(in, soft);
    }
    if (is_sigil(in.flags)) {
        return sigil_seen(in, soft);
    }
    if (((in.flags >> 30u) & 1u) != 0u) {
        return glow_seen(in, soft);
    }
    a *= soft;
    // A picture whose alpha never reaches nought at its edge loses its floor (its corner's) and
    // fades out at its rim, so its square does not show where many lie over one another.
    if ((in.material >> 31u) != 0u && (m.flags & M_HAS_BASE) != 0u) {
        let floor_a = textureSampleLevel(textures[m.tex_base], samp_repeat, vec2<f32>(0.0), 0.0).a * m.base_color.a;
        let q = abs(in.uv * 2.0 - 1.0);
        a *= max(c.a - floor_a, 0.0) / max(c.a * (1.0 - floor_a), 1e-4);
        a *= 1.0 - smoothstep(PICTURE_EDGE, 1.0, max(q.x, q.y));
    }
    let dir = normalize(in.world - frame.camera.xyz);
    let indoor = (in.cell & 1u) != 0u;
    var out: Seen;
    out.additive = (m.flags & M_ADDITIVE) != 0u;
    if (out.additive) {
        var light = c.rgb;
        if ((in.flags & 1u) != 0u) {
            if (((in.flags >> 13u) & 1u) == 0u) {
                // A magic lamp's halo: its own colour at retail's strength, never raised by the night.
                light = c.rgb * (1.0 + m.emissive.x) * (1.0 - fog_amount(distance(in.world.xy, frame.camera.xy)));
                if (has(F_PHYSICAL)) {
                    light *= MAGIC_HALO * select(lamp_day_share(), 1.0, indoor);
                } else {
                    light = min(light * pre_exposure(), vec3<f32>(HDR_MOST));
                }
                out.colour = vec4<f32>(light, a);
                return out;
            }
            // Warm and dim, the whole sprite flickering with its flame.
            let seed = bitcast<u32>(floor(in.center.x * 4.0)) ^ (bitcast<u32>(floor(in.center.y * 4.0)) * 7919u);
            light = luma(c.rgb) * LIGHT_SPRITE * LIGHT_SPRITE_GAIN * flicker(1u, seed, 6.0);
            // By day it fades as its lamp's light does.
            light *= select(lamp_day_share(), 1.0, indoor);
        }
        if ((in.flags & VEIL) != 0u && (in.flags >> 30u) == 0u) {
            out.colour = vec4<f32>(veil_light(light, m.emissive.x, in.world), a);
            return out;
        }
        out.colour = vec4<f32>(additive_light(light * glow, m.emissive.x, in.world), a);
        return out;
    }
    let bits = G_FOLIAGE | select(0u, G_INDOOR, indoor);
    // A luminous blended picture is self-lit as retail draws it, never glowing past it.
    let self_lit = c.rgb * m.emissive.x / max(pre_exposure(), 1e-6);
    var light = c.rgb * in.l1 + in.l0;
    if (in.lit.x != 1.0) {
        light = forward_light(c.rgb, in.world, -dir, -dir, 0.9, 0.0, 0.0, bits, in.clip.xy);
    }
    let lit = max(light, self_lit);
    out.fixed = clamp(luma(self_lit) / max(luma(lit), 1e-12), 0.0, 1.0);
    if (in.l5.w > 0.5) {
        out.colour = vec4<f32>(min(lit * pre_exposure(), vec3<f32>(HDR_MOST)), a);
        return out;
    }
    out.colour = vec4<f32>(through_air(lit, in.world, dir, indoor), a);
    return out;
}

// Smoke's and mist's share of the upscaler's reactive mask over their coverage: they drift slowly
// and softly, so the picture behind keeps its history and does not shimmer through them.
const SOFT_REACTIVE: f32 = 0.3;

@fragment
fn fs_particle(in: PartOut, @builtin(front_facing) front: bool) -> SortedOut {
    let s = particle_seen(in, front);
    var out = sorted_seen(s.colour, s.additive, s.fixed);
    if (!is_beam(in.flags) && ((in.flags & 3u) == 2u || (in.flags & 4096u) != 0u)) {
        out.reactive = vec4<f32>(clamp(out.colour.a * SOFT_REACTIVE, 0.0, 1.0));
    }
    // One blend for both kinds: each multiplied by its own alpha, an added one covering nothing.
    let added = (in.cell & 2u) != 0u;
    out.colour = vec4<f32>(out.colour.rgb * out.colour.a, select(out.colour.a, 0.0, added));
    if (!added) {
        out.added = vec4<f32>(out.added.rgb * out.added.a, out.added.a);
    } else {
        out.added.a = 0.0;
    }
    return out;
}

@fragment
fn fs_particle_oit(in: PartOut, @builtin(front_facing) front: bool) -> OitOut {
    let s = particle_seen(in, front);
    return oit_seen(s.colour, s.additive, s.fixed, in.world);
}
