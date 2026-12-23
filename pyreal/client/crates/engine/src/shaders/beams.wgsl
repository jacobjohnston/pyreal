// A beam of light (`beams.rs`): a rod drawn as a white-hot core of its own width in a soft halo of
// its colour, shot out along its length as it is born, pulses running along it. Its rod is widened
// into a tube round it, and each pixel lights by how near its ray passes the rod.

const BEAM: u32 = 4099u;
// The tube's reach round the rod, metres; the halo's width within it, a wider faint glow's, and the
// fewest pixels across the core is drawn.
const BEAM_REACH: f32 = 0.3;
const BEAM_HALO: f32 = 0.045;
const BEAM_GLOW: f32 = 0.08;
const BEAM_PIXELS: f32 = 1.2;
// How bright its core, its halo and its glow are, in multiples of white on screen.
const BEAM_CORE_GAIN: f32 = 6.0;
const BEAM_HALO_GAIN: f32 = 1.2;
const BEAM_GLOW_GAIN: f32 = 0.2;
// The seconds it takes to shoot along its length, and its head's flare there.
const BEAM_SHOT: f32 = 0.12;
const BEAM_HEAD: f32 = 2.0;
// Its pulses: how far apart, metres, how fast they run, metres a second, and how much they add.
const BEAM_PULSE_APART: f32 = 2.2;
const BEAM_PULSE_SPEED: f32 = 9.0;
const BEAM_PULSE: f32 = 0.6;

fn is_beam(flags: u32) -> bool {
    return (flags & BEAM) == BEAM;
}

// A corner of a beam's tube from its rod's corner `world`: pushed out from the rod to the tube's
// reach and past its ends. Its half length along the rod and the rod's radius, from the corner.
fn beam_tube(centre: vec3<f32>, axis: vec3<f32>, world: vec3<f32>, out: ptr<function, vec4<f32>>) -> vec3<f32> {
    let along = dot(world - centre, axis);
    let on = centre + axis * along;
    let out_from = world - on;
    let r = length(out_from);
    *out = vec4<f32>(axis * abs(along), r);
    let side = select(vec3<f32>(0.0, 0.0, 1.0), out_from / max(r, 1e-6), r > 1e-6);
    return on + side * BEAM_REACH + axis * sign(along) * BEAM_REACH;
}

// A beam's light at pixel `in`: its rod from `in.center - in.glow.xyz` to `in.center + in.glow.xyz`,
// its radius `in.glow.w`.
fn beam_seen(in: PartOut, front: bool) -> Seen {
    let eye = frame.camera.xyz;
    let a = in.center - in.glow.xyz;
    let ab = 2.0 * in.glow.xyz;
    // Seen from outside its tube, only the near side is drawn.
    let ea = clamp(dot(eye - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
    if (!front && distance(eye, a + ab * ea) > BEAM_REACH) {
        discard;
    }
    let rd = normalize(in.world - eye);
    let w0 = eye - a;
    let b = dot(rd, ab);
    let c = dot(ab, ab);
    let s = clamp((dot(ab, w0) - b * dot(rd, w0)) / max(c - b * b, 1e-6), 0.0, 1.0);
    let t = max(b * s - dot(rd, w0), 0.0);
    let d = distance(eye + rd * t, a + ab * s);
    let px = t * 1.2 / max(frame.params.w, 1.0);
    let rc = max(in.glow.w, px * BEAM_PIXELS);
    // A core thinner than a pixel keeps its light, spread over the pixel.
    let thin = in.glow.w / rc;
    let core = exp(-d * d / (rc * rc)) * thin;
    let halo = exp(-d * d / (BEAM_HALO * BEAM_HALO));
    let glow = exp(-d / BEAM_GLOW) * (1.0 - smoothstep(BEAM_REACH * 0.6, BEAM_REACH, d));
    // Shot out from its root, its head flaring as it goes.
    let secs = f32((in.flags >> 2u) & 1023u) / 1023.0;
    let long = sqrt(c);
    let front_at = secs / BEAM_SHOT;
    let u = s;
    let shot = 1.0 - smoothstep(front_at - 0.02, front_at, u);
    let head = exp(-squared((u - front_at) * long / 0.3)) * BEAM_HEAD * step(secs, BEAM_SHOT * 1.5);
    // Pulses running out along it, each beam on its own beat.
    let seed = f32((in.flags >> 13u) & 0x1FFFFu) * 0.000731;
    let time = frame.sun_light.w;
    let f = fract(u * long / BEAM_PULSE_APART - time * BEAM_PULSE_SPEED / BEAM_PULSE_APART + seed);
    let pulse = 1.0 + BEAM_PULSE * exp(-squared((f - 0.5) * 5.0));
    let m = materials[in.material & 0xFFFFFFu];
    let tint = m.base_color.rgb / max(max(m.base_color.r, max(m.base_color.g, m.base_color.b)), 1e-4);
    let hot = mix(tint, vec3<f32>(1.0), 0.55);
    let light = (hot * core * BEAM_CORE_GAIN + tint * (halo * BEAM_HALO_GAIN + glow * BEAM_GLOW_GAIN))
        * (shot * pulse + head) * clamp(in.alpha, 0.0, 1.0);
    var out: Seen;
    out.additive = true;
    out.colour = vec4<f32>(additive_light(light, 0.0, in.world), 1.0);
    return out;
}
