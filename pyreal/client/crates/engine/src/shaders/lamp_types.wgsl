// One of the frame's lamps (`lamps::lamp_bytes`), shared by the cluster build and the lighting.

struct Lamp {
    position: vec3<f32>,
    range: f32,
    // Colour times luminous intensity, scene units at a metre.
    colour: vec3<f32>,
    // Bits 0-7 the flicker (0 steady, 1 flame, 2 embers); bit 8 indoors; bit 9 shadowed; bit 10
    // the dats' own (its light held within a metre); bit 11 a flame found without a light; bit 12
    // magic, the dats' light of a colour no lamp burns (a portal's, a spell's); bit 13 an acid
    // body's glow; bit 14 a strike of lightning; bit 15 a portal's own light (`gates::lamp`); bit
    // 16 a held thing's light (`glow::HELD_SHARE`); bit 17 a moving object's light, not burned in;
    // bit 18 a swamp vent's faint firelight (`lamps::LampKind::Vent`); bit 19 a beam's
    // (`lamps::LampKind::Beam`), its brightness in `intensity`.
    flags: u32,
    // The client's light: colour times intensity; a beam's, its rod's half (`lamp_retail`).
    retail: vec3<f32>,
    // Bits 0-7 its ray-traced shadow's slot (255 none); above, a seed.
    slot: u32,
    // The object it belongs to (its fixture never shadows it), low 24 bits; above, how many lamps
    // alike in one place it stands for, less one.
    object: u32,
    // The rooms it lights, as box records after the lamps (first, count); no count for everywhere.
    rooms_first: u32,
    rooms_count: u32,
    // The client's intensity, which `retail`'s colour is multiplied by.
    intensity: f32,
}

// A beam's lamp (`lamps::LampKind::Beam`, bit 19): its rod's half in place of the client's light.
const LAMP_BEAM: u32 = 524288u;
// A room's own authored lamp (`lamps::LampKind::Authored`, bit 20).
const LAMP_AUTHORED: u32 = 1048576u;
// A pack's light of a colour no lamp burns (`lamps::warm`, bit 21), lit in it at its brightness.
const LAMP_COLOURED: u32 = 2097152u;

// Where lamp `l` lights `p` from: its place, or a beam's rod's nearest point.
// How many lamps alike in one place `l` stands for (`lamps::merge_copies`).
fn lamp_copies(l: Lamp) -> f32 {
    return f32((l.object >> 24u) + 1u);
}

fn lamp_at(l: Lamp, p: vec3<f32>) -> vec3<f32> {
    if ((l.flags & LAMP_BEAM) == 0u) {
        return l.position;
    }
    let t = clamp(dot(p - l.position, l.retail) / max(dot(l.retail, l.retail), 1e-6), -1.0, 1.0);
    return l.position + l.retail * t;
}

// How far from its place a lamp reaches: its range, past either end of a beam's rod.
fn lamp_reach(l: Lamp) -> f32 {
    return l.range + select(0.0, length(l.retail), (l.flags & LAMP_BEAM) != 0u);
}

// The client's light of `l`: colour times intensity; a beam's, its own colour at its strength.
fn lamp_retail(l: Lamp) -> vec3<f32> {
    if ((l.flags & LAMP_BEAM) == 0u) {
        return l.retail;
    }
    let top = max(max(l.colour.r, max(l.colour.g, l.colour.b)), 1e-8);
    return l.colour / top * MAGIC_INTENSITY * l.intensity;
}

// The clusters' lamp lists (`renderer::cluster_bytes`), after what each lamp gives off this frame.
struct ClusterLamps {
    now: array<LampNow, 1024>,
    lists: array<u32>,
}

// What the cluster build works out for a lamp each frame. Outdoors under the physical light, all
// `outdoor_lamps` lights by; any other's: its sway in `place`, a reach of nothing
// (`LAMP_ELSEWHERE`), and in `light` what its flicker multiplies its colour by.
struct LampNow {
    // Where it is, and one over its reach squared (below nought for a beam's).
    place: vec4<f32>,
    // Its light before distance and facing, and bits: 0-7 its shadow's slot, 8 magic.
    light: vec4<f32>,
    // Its glass and flame's colour and radius.
    glow: vec4<f32>,
}
const LAMP_ELSEWHERE: f32 = 1e30;

// How far from its place `l` lights anything this frame: outdoors under the physical light, where
// `outdoor_lamp` ends.
fn lamp_lit_reach(l: Lamp) -> f32 {
    if (!has(F_PHYSICAL) || (l.flags & 256u) != 0u) {
        return lamp_reach(l);
    }
    return outdoor_reach(l) + lamp_reach(l) - l.range;
}

// A room's whole light (retail's one) for its lamps, scene units (`renderer::room_lamp_scale`).
fn room_whole() -> vec3<f32> {
    return vec3<f32>(frame.indoor_light.w);
}

// A lamp's light in a room at `d2` metres squared, before the face it falls on: an inverse square
// windowed to its reach, held no nearer than half a metre (a flame is not a point; a retail lamp a
// metre, as its own fall-off holds), and no more than its whole light in its own colour, as retail
// clamps each light. Where the rooms set a core (`frame.rooms.z`), its whole light reaches no
// farther: past it the inverse square dims it, however strong the dats make it.
fn room_lamp(l: Lamp, d2: f32) -> vec3<f32> {
    let window = clamp(1.0 - d2 / (l.range * l.range), 0.0, 1.0);
    let least = select(0.25, 1.0, (l.flags & 1024u) != 0u);
    let top = max(max(l.colour.r, max(l.colour.g, l.colour.b)), 1e-8);
    let core = frame.rooms.z;
    var colour = l.colour;
    if (core > 0.0) {
        colour *= min(1.0, room_whole().x * core * core / top);
    }
    return min(colour * (window * window / (max(d2, least) + least)), l.colour / top * room_whole());
}

// How far flickering room lamp `l`'s light has swayed at clock `t`, as its flame leans and
// settles, up to the rooms' sway (`frame.rooms_sway.x`); a creature of fire's (3) quicker.
fn lamp_sway(l: Lamp, t: f32) -> vec3<f32> {
    let kind = l.flags & 255u;
    let sway = frame.rooms_sway.x;
    if (sway <= 0.0 || (l.flags & 256u) == 0u || (kind != 1u && kind != 3u)) {
        return vec3<f32>(0.0);
    }
    let s = f32((l.slot >> 8u) & 4095u) * 0.37;
    let w = t * select(2.3, 4.1, kind == 3u);
    let x = sin(w + s) * 0.6 + sin(w * 2.7 + s * 3.1) * 0.4;
    let y = sin(w * 1.3 + s * 1.7) * 0.6 + sin(w * 3.1 + s * 0.7) * 0.4;
    return vec3<f32>(x, y, 0.5 * sin(w * 1.9 + s * 2.3)) * sway;
}

// Outdoor lamps as the old renderer's Better Lighting lit them (render-hifi's lamps): an authored
// lamp's colour pulled most of the way to lamplight, a found flame's to firelight, embers' own; a windowed inverse square softened inside a core, at a gain over the night's ambient.
const LAMPLIGHT: vec3<f32> = vec3<f32>(1.0, 0.56, 0.26);
const FIRE: vec3<f32> = vec3<f32>(1.0, 0.52, 0.18);
const EMBER: vec3<f32> = vec3<f32>(1.0, 0.2, 0.04);
const OUTDOOR_GAIN: f32 = 12.0;
// How bright an acid body's glow is outdoors, of a full lamp's.
const ACID_LAMP: f32 = 0.45;
// How bright a portal's own light is outdoors, and a beam's at its brightest.
const PORTAL_LAMP: f32 = 0.5;
const BEAM_LAMP: f32 = 0.025;
// A held thing's light's share of its kind's outdoors (`glow::HELD_SHARE`).
const HELD_SHARE: f32 = 0.25;
// The candela, scene units, a pack's coloured light is as bright as its other lamps from: 30 lumens.
const COLOURED_FULL: f32 = 2.39e-4;
const OUTDOOR_CORE: f32 = 0.6;
// A strike's lamp's intensity (the client's units) that lights as a bright lamp does.
const LIGHTNING_UNITS: f32 = 40.0;
// How many times a bright lamp a full strike lights with.
const LIGHTNING_GAIN: f32 = 4.0;

// `c` pulled `k` toward `to`, its brightest channel one.
fn toward(c: vec3<f32>, to: vec3<f32>, k: f32) -> vec3<f32> {
    let m = mix(c, to, k);
    return m / max(max(m.r, max(m.g, m.b)), 1e-4);
}

// The most intensity a magic light lights with (`lamps::MAGIC_INTENSITY`).
const MAGIC_INTENSITY: f32 = 4.0;

// Whether a lamp is magic (`lamps::warm`): a portal's or a spell's light.
fn magic(l: Lamp) -> bool {
    return (l.flags & 4096u) != 0u;
}

// An outdoor lamp's colour, its brightest channel one.
fn outdoor_colour(l: Lamp) -> vec3<f32> {
    let retail = lamp_retail(l);
    let top = max(max(retail.r, max(retail.g, retail.b)), 1e-4);
    if ((l.flags & 16384u) != 0u) {
        return retail.rgb / top;
    }
    if ((l.flags & 2048u) != 0u) {
        // A blue fire's (a creature of blue fire) keeps its own colour.
        if (retail.b > retail.r) {
            return retail.rgb / top;
        }
        return toward(retail.rgb / top, FIRE, 0.6);
    } else if ((l.flags & 255u) == 2u) {
        return EMBER;
    } else if (magic(l) || (l.flags & LAMP_COLOURED) != 0u) {
        // Its own colour as paled, not lamplight's.
        return l.colour / max(max(l.colour.r, max(l.colour.g, l.colour.b)), 1e-8);
    }
    return toward(retail.rgb / top, LAMPLIGHT, 0.75);
}

// How far an outdoor lamp's light goes, metres.
fn outdoor_reach(l: Lamp) -> f32 {
    let falloff = l.range / 1.5;
    var reach = clamp(falloff * 2.0, 5.0, 16.0);
    if ((l.flags & 2048u) != 0u) {
        reach = clamp(falloff * 1.5, 4.0, 10.0);
    } else if ((l.flags & 255u) == 2u) {
        reach = 4.0;
    } else if ((l.flags & 8192u) != 0u) {
        reach = clamp(falloff, 4.0, 8.0);
    } else if ((l.flags & 32768u) != 0u) {
        reach = clamp(falloff, 4.0, 10.0);
    } else if (magic(l)) {
        reach = clamp(falloff, 3.0, 6.0);
    }
    if ((l.flags & 16384u) != 0u) {
        reach = clamp(falloff, 4.0, 16.0);
    }
    if ((l.flags & LAMP_BEAM) != 0u) {
        reach = clamp(falloff, 1.5, 3.0);
    }
    return min(reach, l.range);
}

// An outdoor lamp's light before its distance, gain, flicker and the face it falls on.
fn outdoor_light(l: Lamp) -> vec3<f32> {
    let retail = lamp_retail(l);
    let top = max(max(retail.r, max(retail.g, retail.b)), 1e-4);
    let colour = outdoor_colour(l);
    var bright = clamp(top / 100.0, 0.3, 1.0);
    if ((l.flags & 2048u) != 0u) {
        bright = 0.9 * outdoor_share(l);
    } else if ((l.flags & 255u) == 2u) {
        bright = 0.18;
    } else if ((l.flags & 8192u) != 0u) {
        // An acid body's glow washes the ground round it.
        bright = ACID_LAMP;
    } else if ((l.flags & 32768u) != 0u) {
        // A portal washes the ground round it in its colour.
        bright = PORTAL_LAMP;
    } else if (magic(l)) {
        // A soft glow round it, as neither retail nor the old renderer lit the ground with one.
        bright = 0.25;
    } else if ((l.flags & LAMP_COLOURED) != 0u) {
        // As bright as its lumens up to a pack lamp's, and by how much of it shows.
        let candela = max(l.colour.r, max(l.colour.g, l.colour.b));
        bright *= min(l.intensity, candela / COLOURED_FULL);
    }
    if ((l.flags & 16384u) != 0u) {
        // A strike of lightning: as bright as its flash, for a moment.
        bright = top / LIGHTNING_UNITS * LIGHTNING_GAIN;
    }
    if ((l.flags & LAMP_BEAM) != 0u) {
        // A beam's light, a strip along it as bright as the beam is.
        bright = BEAM_LAMP * l.intensity;
    }
    if ((l.flags & 65536u) != 0u) {
        bright *= HELD_SHARE;
    }
    return colour * bright;
}

// What distance leaves of an outdoor lamp's light: `d2` the metres squared, `x2` those over its
// reach squared.
fn outdoor_far(d2: f32, x2: f32) -> f32 {
    let window = clamp(1.0 - x2 * x2, 0.0, 1.0);
    return window * window / (d2 + OUTDOOR_CORE * OUTDOOR_CORE);
}

// An outdoor lamp's light `d` metres off, before its gain, flicker and the face it falls on.
fn outdoor_lamp(l: Lamp, d: f32) -> vec3<f32> {
    let x = d / outdoor_reach(l);
    return outdoor_light(l) * outdoor_far(d * d, x * x);
}

// How much of a lamp's outdoor light it gives: a vent's (`lamps::LampKind::Vent`) its intensity.
fn outdoor_share(l: Lamp) -> f32 {
    return select(1.0, l.intensity, (l.flags & 262144u) != 0u);
}

// The outdoor lamps' gain: the old renderer's units (the dats' linear ambient) at the sky's scale.
fn outdoor_lamp_scale() -> f32 {
    let lin_base = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    return OUTDOOR_GAIN * luma(frame.sky_light.rgb) / max(luma(lin_base), 1e-6);
}

// The share of a pack's coloured light that shows by day: it tints the shade and leaves it shade.
const COLOURED_DAY: f32 = 0.08;

// How much of an outdoor lamp's light the hour leaves it: all but a pack's coloured one's.
fn hour_share(l: Lamp) -> f32 {
    let day = smoothstep(0.05, 0.4, saturate(frame.sun_dir.w));
    return select(1.0, mix(1.0, COLOURED_DAY, day), (l.flags & LAMP_COLOURED) != 0u);
}

// The share of the brightest outdoor lamp's light a metre off that the day leaves it over the
// open sun and sky (`lamps_held`): a lamp's light sprite, its glow in the air, fades with it.
fn lamp_day_share() -> f32 {
    let near = outdoor_lamp_scale() / (1.0 + OUTDOOR_CORE * OUTDOOR_CORE);
    return luma(lamps_held_open(vec3<f32>(near), false)) / max(near, 1e-12);
}
