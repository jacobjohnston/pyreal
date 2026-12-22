// Portals in the world (`gates.rs`, `puffs::GATE`): a smoke whirl's arms (`smoke.wgsl`'s, Dark
// Vapor's) on a funnel standing flat in its doorway, sunk away from the eye, the arms
// winding in to a dense heart, their noise drawn in along them so they turn faster the nearer they
// come. They glow in the portal's colour, paling to a bright core at its heart, over the funnel's
// see-through body, shaded by its own light from above and brighter down its throat. The
// light is its own, so it reads alike by day and by night.

const GATE_KIND: u32 = 7u;
// As a smoke whirl's: how much its arms wind (radians over its radius), how fast they turn
// (radians a second) and draw in (radii a second); its noise's ring, its cells across its radius
// and how much denser its heart is.
const GATE_WHIRL: vec3<f32> = vec3<f32>(8.0, 0.9, 0.22);
const GATE_RING: f32 = 2.5;
// Its arms in all, and their sets: how many arms each holds, its share of the turning rate, and
// its strength.
const GATE_ALL: f32 = 8.0;
const GATE_SETS: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(3.0, 1.0, 1.0),
    vec3<f32>(3.0, 0.5, 0.45),
    vec3<f32>(2.0, 1.5, 0.75),
);
// How far an arm's curve bends (radians) and how often along its length; the narrowest and widest
// arms (a power on their profile) and how much each swells and narrows along its length.
const GATE_BEND: vec2<f32> = vec2<f32>(0.35, 6.0);
const GATE_WIDTH: vec2<f32> = vec2<f32>(0.45, 1.9);
const GATE_SWELL: f32 = 0.35;
// Where the arms end (over its radius): about this far, give or take two waves round it.
const GATE_END: vec3<f32> = vec3<f32>(0.8, 0.11, 0.07);
// How much of an arm's strength lies between it and the next, where they overlap.
const GATE_OVERLAP: f32 = 0.12;
const GATE_CELLS: f32 = 3.0;
const GATE_HEART: f32 = 1.5;
// Its half thickness at its heart and its rim, over its radius; how far noise wears its edge and
// how sharp a lump's edge is.
const GATE_THICK: vec2<f32> = vec2<f32>(0.16, 0.36);
const GATE_ERODE: f32 = 0.6;
const GATE_EDGE: f32 = 0.35;
// Its extinction (a radius) at its densest; its glow in multiples of its colour; its bright core, as
// retail's swirl is palest where its pictures overlap (radius over its radius, extra glow at its
// middle, how white it burns); the bright ring round the core (radius, width, gain) and how white
// it burns.
const GATE_DENSE: f32 = 3.0;
const GATE_GLOW: f32 = 1.2;
const GATE_CORE: vec3<f32> = vec3<f32>(0.35, 0.9, 0.3);
const GATE_RIM: vec3<f32> = vec3<f32>(0.22, 0.1, 1.4);
const GATE_WHITE: f32 = 0.15;
// The colours (their brightest channel) under which its glow dims, to the share it keeps.
const GATE_DIM: vec3<f32> = vec3<f32>(0.45, 0.7, 0.2);
// How deep its funnel is (over its radius): how far its heart lies behind its rim.
const GATE_FUNNEL: f32 = 1.0;
// How much faster than its clock it turns.
const GATE_PACE: f32 = 1.3;
// Seen nearer edge on than this (how square to the eye it stands, a cosine, from and to), its flat
// layer gives way to a line of glow along its own plane, so it never vanishes (`gates::SWITCH`):
// the line's reach and its widest (over its radius, a fifth of its width), its glow, how much of
// what is behind it it hides, how fast its wisps drift along it (radii a second), how far down its
// funnel it stands (a share of its depth), where the swirl's middle is seen, and how square to the
// eye (a cosine) it must be seen to stand there: seen edge on it stands in the portal's plane, so it
// never jumps as the eye crosses it.
const GATE_SWITCH: vec2<f32> = vec2<f32>(0.1, 0.4);
const GATE_LINE: vec4<f32> = vec4<f32>(0.85, 0.34, 1.0, 0.15);
const GATE_DRIFT: f32 = 0.5;
const GATE_LINE_SUNK: vec2<f32> = vec2<f32>(0.2, 0.2);
// How far its face may stand before the portal's own plane at its middle (none at its rim), and
// over how much it fades past that, over its radius: retail's swirl drifts 0.6 m forward as it
// shrinks, so it keeps within its doorway.
const GATE_PROUD: vec2<f32> = vec2<f32>(0.19, 0.08);
// Where in its thickness (over the half thickness) its smoke is read, in front and behind.
const GATE_DEPTH: f32 = 0.6;
// Its body, the funnel's face under the arms, lit from above by its own light: how much of what is
// behind it it hides and its glow (in multiples of its colour); the share its unlit walls keep and
// how much brighter its throat is, toward its core; its bright lip (where over its radius, width, gain); where it fades
// out (over its radius, from and to).
const GATE_BODY: vec2<f32> = vec2<f32>(0.55, 0.6);
const GATE_SHADE: vec2<f32> = vec2<f32>(0.1, 0.25);
const GATE_LIP: vec3<f32> = vec3<f32>(0.68, 0.12, 0.4);
const GATE_SKIN: vec2<f32> = vec2<f32>(0.55, 0.86);
// How much of the body's shading the arms take where it lies behind them, and the least of their
// glow they keep where it is darkest.
const GATE_SELF: f32 = 1.0;
const GATE_ARMS_LEAST: f32 = 0.5;
// How much of what is behind them the arms hide past the body, where they glow over the world, and
// how much the arms and body hide where shaded darkest.
const GATE_LOOSE: f32 = 0.3;
const GATE_SEEN: f32 = 0.25;
// How much of the daylight its body gives back.
const GATE_DAY: f32 = 0.6;

// A bell round 0 that is 1 there: a square, never `pow` of what may be below 0, which Vulkan and
// Direct3D leave undefined.
fn gate_bell(x: f32) -> f32 {
    return exp(-x * x);
}

// An arm's profile across it at `phase` (radians, its middle at 0), narrowed by `power`. Its base is
// kept from dipping below 0, as a fast cosine may, where `pow` would give NaN.
fn gate_arm(phase: f32, power: f32) -> f32 {
    return pow(max(0.5 + 0.5 * cos(phase), 0.0), power);
}

// How far its funnel's face lies behind its rim at `out` (over its radius) from its middle: its
// heart sunk back away from the eye, so its arms run down into it.
fn gate_sunk(out: f32, radius: f32) -> f32 {
    let x = 1.0 - min(out, 1.0);
    return -GATE_FUNNEL * radius * x * x;
}

// `smoke_value`, its cell's eight corners hashed together: the same noise for less work.
fn gate_value(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = fract(i * 0.1031);
    let b = fract((i + 1.0) * 0.1031);
    let x = vec4<f32>(a.x, b.x, a.x, b.x);
    let y = vec4<f32>(a.y, a.y, b.y, b.y);
    let flat = y * (y + 31.32);
    let low = x * (a.z + 31.32) + flat + a.z * (x + 31.32);
    let high = x * (b.z + 31.32) + flat + b.z * (x + 31.32);
    let c = mix(fract(((x + low) + (y + low)) * (a.z + low)), fract(((x + high) + (y + high)) * (b.z + high)), u.z);
    let r = mix(c.xz, c.yw, u.x);
    return mix(r.x, r.y, u.y);
}

// `smokes_fbm3` of it.
fn gate_fbm3(p: vec3<f32>) -> f32 {
    let q = vec3<f32>(p.y * 1.6 + p.x * 1.2, p.x * 1.6 - p.y * 1.2, p.z * 1.7) + 11.3;
    let r = vec3<f32>(q.y * 1.6 + q.x * 1.2, q.x * 1.6 - q.y * 1.2, q.z * 1.7) + 11.3;
    return (0.5 * gate_value(p) + 0.25 * gate_value(q) + 0.125 * gate_value(r)) / 0.875;
}

// Its smoke at `q` (from its middle, metres): extinction a metre (x) and glow (y).
fn gate_at(q: vec3<f32>, axis: vec3<f32>, u: vec3<f32>, v: vec3<f32>, radius: f32, seed: f32,
           time: f32) -> vec2<f32> {
    let flat = q - axis * dot(q, axis);
    let out = length(flat) / radius;
    if (out >= 1.0) {
        return vec2<f32>(0.0);
    }
    // How far it lies off its funnel's face.
    let along = dot(q, axis) - gate_sunk(out, radius);
    let cells = GATE_CELLS / radius;
    // Wound evenly, its noise laid round the axis and drawn in.
    let angle = atan2(dot(flat, v), dot(flat, u));
    let turn = angle - GATE_WHIRL.x * out + time * GATE_WHIRL.y;
    let ring = smokes_cs(turn) * GATE_RING;
    let nq = vec3<f32>(ring, (out + time * GATE_WHIRL.z) * GATE_CELLS + along * cells * 0.5) + seed;
    let warp = vec3<f32>(gate_value(nq * 0.6 + 3.1), gate_value(nq * 0.6 + 8.7), 0.5) - 0.5;
    let n = gate_fbm3(nq + warp * 1.4);
    // Its arms in sets, each set turning at its own rate and as strong as it is, so arms slide
    // past and over one another. Each arm its own: its curve bends as it winds, it is wider or
    // thinner than the next, swelling and narrowing along its length, and it ends at its own reach,
    // so the rim is ragged, not round.
    let spread = smoothstep(0.05, 0.3, out);
    let wound = angle - GATE_WHIRL.x * out + GATE_BEND.x * sin(out * GATE_BEND.y + angle * 2.0 + seed);
    var joined = 0.0;
    var reach = 0.0;
    for (var j = 0; j < 3; j++) {
        let count = GATE_SETS[j].x;
        let bent = wound + time * GATE_WHIRL.y * GATE_SETS[j].y + f32(j) * 2.1 + seed;
        let lane = floor(count * bent / 6.2831853 + 0.5);
        let which = lane - count * floor(lane / count) + f32(j) * 3.0;
        let own = fract(sin(which * 12.9898 + seed) * 43758.5453);
        let width = mix(GATE_WIDTH.x, GATE_WIDTH.y, own) * (1.0 + GATE_SWELL * sin(out * 9.0 + which * 1.7));
        // As narrow as one of all of them would be in a single set.
        let narrow = (GATE_ALL / count) * (GATE_ALL / count);
        let shape = gate_arm(count * bent, narrow / width);
        let end = GATE_END.x + GATE_END.y * sin(3.0 * bent + seed) + GATE_END.z * sin(5.0 * bent + seed * 2.0);
        let tip = smoothstep(end + 0.04, end - 0.22, out);
        joined = 1.0 - (1.0 - joined) * (1.0 - shape * tip * GATE_SETS[j].z);
        reach = max(reach, tip * pow(shape, 0.25));
    }
    let arms = mix(1.0, mix(GATE_OVERLAP * reach, 1.0, joined), spread);
    let tip = mix(1.0, reach, spread);
    let thick = radius * mix(GATE_THICK.x, GATE_THICK.y, out);
    let heart = 1.0 + GATE_HEART * exp(-out / 0.3);
    let whirl = arms * heart * exp(-(along * along) / (thick * thick));
    let ball = (1.0 - out * out * out) * smoothstep(1.0, 0.7, out);
    let base = 1.0 - exp(-ball * 2.5);
    let dense = smoothstep(0.0, GATE_EDGE, base - GATE_ERODE * (1.0 - n)) * whirl * tip * GATE_DENSE / radius;
    let rim = gate_bell((out - GATE_RIM.x) / GATE_RIM.y) * GATE_RIM.z;
    let core = 1.0 + GATE_CORE.y * gate_bell(out / GATE_CORE.x);
    return vec2<f32>(dense, (0.35 + 0.9 * n) * (1.0 + rim) * core * arms * tip);
}

// The share of what is behind it a part of the portal hides: `stood`, the share its smoke or body
// stands in the way, `held`, how much of the body lies behind it, and `bright`, how brightly it is lit
// (1 at its fullest). Past the body and where shaded it lets what is behind it show, so it never
// darkens the world, as retail's swirl, drawn by adding light, never does.
fn gate_hides(stood: f32, held: f32, bright: f32) -> f32 {
    return stood * mix(GATE_LOOSE, 1.0, held) * mix(GATE_SEEN, 1.0, clamp(bright, 0.0, 1.0));
}

// The sun's and sky's light outdoors, the room's indoors.
fn gate_daylight(indoor: bool) -> vec3<f32> {
    if (indoor) {
        return frame.indoor_light.rgb;
    }
    if (has(F_PHYSICAL)) {
        return frame.sun_light.rgb * max(frame.sun_dir.z, 0.0) + frame.sky_light.rgb;
    }
    return pow(frame.sun.rgb, vec3<f32>(2.2)) * max(frame.sun_dir.z, 0.0)
        + pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
}

// One layer of the portal of the run `in`, its funnel along `axis` (toward the eye) and kept near
// the portal's own plane (`own`, its facing toward the eye's side): its light, pre-exposed, and how
// much of what is behind it shows through.
fn gate_layer(in: PuffOut, axis: vec3<f32>, own: vec3<f32>) -> vec4<f32> {
    let p = particles[in.index];
    let g = particles[p.material & 0x7FFFu];
    let c = vec3<f32>(g.m0.w, g.m1.w, g.m2.w);
    let radius = max(g.m2.y, 0.1);
    let seed = g.m1.x * 97.0;
    let time = frame.wind.w * GATE_PACE;
    let tint = puff_tint(g.flags);
    let heart_tint = vec3<f32>(g.m0.y, g.m0.z, g.m1.z);
    // A dark portal's (a shadow's) smoke barely glows.
    let lit = mix(GATE_DIM.z, 1.0, smoothstep(GATE_DIM.x, GATE_DIM.y, max(max(tint.r, tint.g), tint.b)));
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let wall = ice_room(in.clip.xy, 0.0);
    // Seen face on, the ray crosses the funnel nearly along its axis, where its smoke hardly
    // changes: it is read where the ray meets the funnel's face, through its whole thickness there.
    let dn = dot(dir, axis);
    // No part of the funnel lies farther than its radius from its middle.
    let off = cross(c - eye, dir);
    if (dn > -0.05 || dot(off, off) >= radius * radius) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let to = dot(c - eye, axis);
    // Only what stands before its rim hides it: a doorway's back, behind its sunk heart, never shows
    // through it, and the floor before it still cuts its foot. Where it is hidden whole, no more is
    // worked out.
    let lead = GATE_PROUD.y * radius / abs(dn);
    let clear_of = smoothstep(-lead, lead, wall - to / dn);
    if (clear_of <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // The first place the ray meets the funnel's face, between its rim's plane and its heart's depth:
    // stepped for the first crossing, then halved down to it.
    var near = to / dn;
    var far = (to - GATE_FUNNEL * radius) / dn;
    let stride = (far - near) / 12.0;
    for (var k = 1; k <= 12; k++) {
        let at = to / dn + stride * f32(k);
        let r = eye + dir * at - c;
        let h = dot(r, axis);
        if (h <= gate_sunk(length(r - axis * h) / radius, radius)) {
            far = at;
            near = at - stride;
            break;
        }
    }
    for (var k = 0; k < 6; k++) {
        let mid = (near + far) * 0.5;
        let r = eye + dir * mid - c;
        let h = dot(r, axis);
        if (h <= gate_sunk(length(r - axis * h) / radius, radius)) {
            far = mid;
        } else {
            near = mid;
        }
    }
    let t = (near + far) * 0.5;
    let q = eye + dir * t - c;
    let s = length(q - axis * dot(q, axis)) / radius;
    if (t <= 0.0 || s >= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Kept near its own plane as retail's swirl is, the more so the more nearly it is seen face on.
    let square = max(dot(own, normalize(eye - c)), 0.0);
    let proud = radius * (GATE_PROUD.x * (1.0 - s) + (1.0 - square));
    let kept = 1.0 - smoothstep(proud, proud + GATE_PROUD.y * radius, dot(q, own));
    let before = clear_of * kept;
    if (before <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let u = normalize(cross(axis, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 1e-4, 0.0));
    let v = cross(axis, u);
    // Its smoke along the ray in front of its middle and behind it, each through half its
    // thickness (a Gaussian's integral), as much of it as stands before what is behind it.
    let thick = radius * mix(GATE_THICK.x, GATE_THICK.y, s);
    let step = dir * (thick * GATE_DEPTH / abs(dn));
    let a = gate_at(q - step, axis, u, v, radius, seed, time);
    let b = gate_at(q + step, axis, u, v, radius, seed, time);
    let fade = exp(GATE_DEPTH * GATE_DEPTH);
    let here = vec2<f32>((a.x + b.x) * 0.5 * fade, (a.y + b.y) * 0.5);
    let span = thick / abs(dn);
    let through = exp(-here.x * span * 1.7724539 * before);
    // Its body: darker where its walls turn away from the eye and from the light above; brighter
    // down its throat toward its core and on its lip. The arms lie over it, shaded alike in part.
    let flat = q - axis * dot(q, axis);
    let n = normalize(axis - flat / max(s * radius, 1e-4) * (2.0 * GATE_FUNNEL * (1.0 - s)));
    let key = smoothstep(-0.45, 0.45, dot(n, vec3<f32>(0.0, 0.0, 1.0)));
    let deep = (1.0 - s) * (1.0 - s);
    let shade = mix(GATE_SHADE.x, 1.0, pow(max(dot(n, -dir), 0.0), 3.0) * key) * (1.0 + GATE_SHADE.y * deep);
    let lip = gate_bell((s - GATE_LIP.x) / GATE_LIP.y) * GATE_LIP.z;
    let hue = mix(heart_tint, tint, smoothstep(0.15, 0.6, s));
    let rim = gate_bell((s - GATE_RIM.x) / GATE_RIM.y);
    let core = gate_bell(s / GATE_CORE.x);
    let white = min(GATE_WHITE * rim + GATE_CORE.z * core, 1.0) * lit;
    // Past the body the arms glow unshaded over the world.
    let ragged = 0.03 * sin(5.0 * atan2(dot(flat, v), dot(flat, u)) + seed);
    let held = smoothstep(GATE_SKIN.y, GATE_SKIN.x, s + ragged);
    let shaded = mix(1.0, max(shade, GATE_ARMS_LEAST), GATE_SELF * held);
    let glow = mix(hue, vec3<f32>(max(max(hue.r, hue.g), hue.b)), white) * here.y * GATE_GLOW * lit * shaded;
    let cover = GATE_BODY.x * held * before;
    let pale = mix(tint, vec3<f32>(max(max(tint.r, tint.g), tint.b)), GATE_CORE.z * core * lit);
    let body = pale * (shade + lip + GATE_CORE.y * core) * GATE_BODY.y * lit * cover;
    let light = glow * (1.0 - through) + body * through;
    let clear = 1.0 - fog_amount(distance(c.xy, frame.camera.xy));
    let day = min(tint * gate_daylight(p.cell != 0u) * GATE_DAY * (shade + lip) * cover * clear * pre_exposure(), vec3<f32>(HDR_MOST)) * through;
    let hidden = gate_hides(1.0 - through, held, shaded);
    let covered = gate_hides(cover, 1.0, shade);
    return vec4<f32>(additive_light(light, 0.0, c) + day, (1.0 - hidden) * (1.0 - covered));
}

// The line of glow shown as the portal is seen near edge on, seen from along `e`: its disc's edge
// along its own plane (`own`), grown from its middle by `share` both along and across, as tall as it
// is wide at most, in its colour, its wisps drifting along it. Its light, pre-exposed, and how much
// of what is behind it shows through.
fn gate_line(in: PuffOut, e: vec3<f32>, own: vec3<f32>, share: f32) -> vec4<f32> {
    let p = particles[in.index];
    let g = particles[p.material & 0x7FFFu];
    let c = vec3<f32>(g.m0.w, g.m1.w, g.m2.w);
    let radius = max(g.m2.y, 0.1);
    let seed = g.m1.x * 97.0;
    let time = frame.wind.w * GATE_PACE;
    let tint = puff_tint(g.flags);
    let lit = mix(GATE_DIM.z, 1.0, smoothstep(GATE_DIM.x, GATE_DIM.y, max(max(tint.r, tint.g), tint.b)));
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let dn = dot(dir, e);
    let half = GATE_LINE.y * share * 0.5 * radius;
    // Along its plane as the eye sees it, and across that, by the portal's own facing, which never
    // turns with the eye.
    let given = vec3<f32>(g.m1.y, g.m2.z, g.m2.x);
    let along = cross(normalize(vec3<f32>(given.xy, 0.0) + vec3<f32>(1e-4, 0.0, 0.0)), e);
    if (dn > -0.05 || half <= 1e-3 || length(along) < 1e-3) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let d = normalize(along);
    let sunk = GATE_LINE_SUNK.x * smoothstep(0.0, GATE_LINE_SUNK.y, dot(own, e));
    let mid = c - own * (GATE_FUNNEL * radius * sunk);
    let t = dot(mid - eye, e) / dn;
    let q = eye + dir * t - mid;
    let y = dot(q, d) / radius;
    let x = dot(q, cross(d, e));
    let reach = GATE_LINE.x * smoothstep(0.0, 1.0, share);
    if (t <= 0.0 || reach <= 1e-3 || abs(y) > reach * 1.15) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Only what stands before it hides it, so the floor still cuts its foot.
    let lead = GATE_PROUD.y * radius;
    let before = smoothstep(-lead, lead, ice_room(in.clip.xy, 0.0) - t);
    if (before <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Narrowing toward its ends as its disc does, its wisps drawn along it toward its middle.
    let span = sqrt(max(1.0 - (y / reach) * (y / reach), 0.0));
    let wide = max(half * mix(0.35, 1.0, span), 1e-3);
    let n = gate_fbm3(vec3<f32>((abs(y) + time * GATE_DRIFT) * GATE_CELLS * 1.5, x / radius * 4.0, seed));
    let band = exp(-(x * x) / (wide * wide)) * smoothstep(reach * 1.15, reach * 0.85, abs(y));
    let amount = band * (0.45 + 0.9 * n) * smoothstep(0.0, 0.3, share);
    let light = tint * GATE_LINE.z * GATE_GLOW * lit * amount * before;
    return vec4<f32>(additive_light(light, 0.0, c), 1.0 - GATE_LINE.w * amount * before);
}

// The portal of the run `in` draws: its light, pre-exposed and premultiplied, and how much of
// what is behind it shows through. Flat in its doorway along the portal's own facing, its funnel
// sunk away from whichever side the eye is on, it holds still as the eye moves; seen near edge on
// it gives way to a line of glow along its own plane.
fn gate_volume(in: PuffOut) -> vec4<f32> {
    let p = particles[in.index];
    let g = particles[p.material & 0x7FFFu];
    let c = vec3<f32>(g.m0.w, g.m1.w, g.m2.w);
    let strength = clamp(g.alpha, 0.0, 1.0);
    let given = normalize(vec3<f32>(g.m1.y, g.m2.z, g.m2.x));
    let e = normalize(frame.camera.xyz - c + vec3<f32>(0.0, 0.0, 1e-4));
    var own = normalize(vec3<f32>(given.xy, 0.0) + vec3<f32>(1e-4, 0.0, 0.0));
    if (dot(own, e) < 0.0) {
        own = -own;
    }
    let flat_share = smoothstep(GATE_SWITCH.x, GATE_SWITCH.y, dot(own, e));
    var light = vec3<f32>(0.0);
    var hidden = 0.0;
    if (flat_share > 0.0) {
        let a = gate_layer(in, own, own);
        light += a.rgb * flat_share;
        hidden += (1.0 - a.a) * flat_share;
    }
    if (flat_share < 1.0) {
        let b = gate_line(in, e, own, 1.0 - flat_share);
        light += b.rgb;
        hidden = 1.0 - (1.0 - hidden) * b.a;
    }
    return vec4<f32>(light * strength, 1.0 - hidden * strength);
}
