// Portals in the world (`gates.rs`, `puffs::GATE`): an opening standing flat in its doorway onto a
// tunnel of the portal's colour, as portal space is (`portal.wgsl`): deep walls wound with thin
// bright filaments, bands round them and lights flying between, round a far light, all streaming out
// of it toward the eye as they do to one flying through.
// The tunnel is a cone, so where a ray meets its wall is worked out, never marched. It has no rim:
// toward its edge it thins away, torn, its walls before its filaments, as retail's swirl does. The
// light is its own, so it reads alike by day and by night.

const GATE_KIND: u32 = 7u;
// Where its opening ends, over its radius: as far out as retail's swirl's faint edge.
const GATE_OPEN: f32 = 0.87;
// How deep its tunnel runs before it closes (over its opening), and how much longer than that it is
// drawn: its patterns lie along it as along a straight tube seen from its mouth.
const GATE_DEEP: f32 = 3.0;
const GATE_LONG: f32 = 2.3;
// How far off its opening's middle its far end is ever seen (over its opening), how far its end
// sways round and how fast (radians a second), and how much its length bends.
const GATE_ASIDE: f32 = 0.5;
const GATE_SWAY: vec2<f32> = vec2<f32>(0.16, 0.23);
const GATE_BEND: f32 = 0.13;
// How fast its walls turn (radians a second) and stream out toward the eye (openings a second), and
// how much they wind along its length (radians an opening).
const GATE_TURN: f32 = 0.45;
const GATE_FLOW: f32 = 1.3;
const GATE_WIND: f32 = 0.5;
// Its walls' glow at their least and where their noise is thickest, its filaments' and its bands',
// in multiples of its colour; how far apart its bands lie (openings).
const GATE_WALL: vec2<f32> = vec2<f32>(0.018, 0.15);
const GATE_THREAD: f32 = 1.1;
const GATE_BAND: vec2<f32> = vec2<f32>(0.38, 1.5);
// Its filaments, in sets that slide past one another, the last winding the other way: how many each
// holds, how thin they are (a power on their profile) and their strength; how far they bend
// (radians) as they run in and, little enough that none spreads wide, round it.
const GATE_ARMS: array<vec3<f32>, 3> = array<vec3<f32>, 3>(
    vec3<f32>(3.0, 70.0, 1.0),
    vec3<f32>(5.0, 110.0, 0.75),
    vec3<f32>(2.0, 160.0, 0.6),
);
const GATE_STRAY: vec2<f32> = vec2<f32>(0.35, 0.1);
// How much of the daylight its walls give back.
const GATE_DAY: f32 = 0.13;
// Its veil: how far in from its walls it hangs (a share of the opening) and how much it hides.
const GATE_VEIL: vec2<f32> = vec2<f32>(0.6, 0.5);
// Its lights: how many round it and how far apart along it (a share of the way in, a logarithm), the
// share of places that hold one, and their glow.
const GATE_LIGHTS: vec4<f32> = vec4<f32>(5.0, 0.62, 0.55, 3.0);
// Its dashes: how many round it, and their glow.
const GATE_DASHES: vec2<f32> = vec2<f32>(110.0, 0.8);
// The light at its far end: how far out it reaches (over its opening), its glow, how white it burns.
const GATE_END: vec3<f32> = vec3<f32>(0.1, 0.9, 0.35);
// How it thins toward its edge: from and to where its walls go and where its filaments do (over its
// opening), and how far its noise tears that in and out.
const GATE_THIN: vec4<f32> = vec4<f32>(0.45, 0.97, 0.5, 1.07);
const GATE_TORN: f32 = 0.4;
// Its filaments there: how far in they start to curl round it, how much (radians for an opening's
// square), and how much thinner they end.
const GATE_CURL: vec3<f32> = vec3<f32>(0.45, 7.0, 2.5);
// How white its filaments and lights burn.
const GATE_WHITE: vec2<f32> = vec2<f32>(0.22, 0.6);
// How much of what is behind it its dark walls hide, and what glows on them, and the glow from and to
// which it goes from the one to the other.
const GATE_BODY: vec4<f32> = vec4<f32>(0.7, 0.92, 0.15, 0.55);
const GATE_GLOW: f32 = 1.08;
// The colours (their brightest channel) under which its glow dims, to the share it keeps.
const GATE_DIM: vec3<f32> = vec3<f32>(0.45, 0.7, 0.2);
// Seen nearer edge on than this (how square to the eye it stands, a cosine, from and to), its flat
// layer gives way to a line of glow along its own plane, so it never vanishes (`gates::SWITCH`):
// the line's reach and its widest (over its radius, a fifth of its width), its glow, how much of
// what is behind it it hides, and how fast its wisps drift along it (radii a second).
const GATE_SWITCH: vec2<f32> = vec2<f32>(0.1, 0.4);
const GATE_LINE: vec4<f32> = vec4<f32>(0.77, 0.31, 1.0, 0.15);
const GATE_DRIFT: f32 = 0.5;
const GATE_CELLS: f32 = 3.0;
// How much faster than its clock it turns, and over how much (over its radius) what stands before it
// cuts it off.
const GATE_PACE: f32 = 1.3;
const GATE_SOFT: f32 = 0.08;
// How much of what is behind them its filaments hide where its walls have thinned away, and they
// glow over the world.
const GATE_LOOSE: f32 = 0.3;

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

// The share of what is behind it a part of the portal hides, as brightly as it glows (`bright`):
// where its walls stand (`held` 1) the world shows a little through them and hardly through what
// glows on them; where they have thinned away its filaments hide little, and never darken the world, as
// retail's swirl, drawn by adding light, never does.
fn gate_hides(held: f32, bright: f32) -> f32 {
    let within = mix(GATE_BODY.x, GATE_BODY.y, smoothstep(GATE_BODY.z, GATE_BODY.w, bright));
    return mix(GATE_LOOSE * clamp(bright, 0.0, 1.0), within, held);
}

// The sun's and sky's light outdoors; none indoors, where a dim room's exposure would wash its walls
// flat.
fn gate_daylight(indoor: bool) -> vec3<f32> {
    if (indoor) {
        return vec3<f32>(0.0);
    }
    if (has(F_PHYSICAL)) {
        return frame.sun_light.rgb * max(frame.sun_dir.z, 0.0) + frame.sky_light.rgb;
    }
    return pow(frame.sun.rgb, vec3<f32>(2.2)) * max(frame.sun_dir.z, 0.0)
        + pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
}

// `phase` (radians) within one turn, so what is added to it keeps its precision as the clock grows.
fn gate_lap(phase: f32) -> f32 {
    return phase - 6.2831853 * floor(phase / 6.2831853);
}

// How deep into a cone that opens `rim` wide and closes GATE_DEEP in, a ray meets its wall: from `q`
// across its opening, moving `m` across for each step in.
fn gate_meets(q: vec2<f32>, m: vec2<f32>, rim: f32) -> f32 {
    let lean = rim / GATE_DEEP;
    let a = dot(m, m) - lean * lean;
    let b = dot(q, m) + rim * lean;
    let c = rim * rim - dot(q, q);
    return c / max(b + sqrt(max(b * b + a * c, 0.0)), 1e-4);
}

// One layer of the portal of the run `in`, its opening along `axis` (toward the eye): its light,
// pre-exposed, and how much of what is behind it shows through.
fn gate_layer(in: PuffOut, axis: vec3<f32>) -> vec4<f32> {
    let clear_all = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let p = particles[in.index];
    let g = particles[p.material & 0x7FFFu];
    let c = vec3<f32>(g.m0.w, g.m1.w, g.m2.w);
    let radius = max(g.m2.y, 0.1);
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let dn = dot(dir, axis);
    let to = dot(c - eye, axis);
    if (dn > -0.05) {
        return clear_all;
    }
    // Where the ray crosses its opening, over the opening's radius.
    let t = to / dn;
    let open = radius * GATE_OPEN;
    let at = eye + dir * t - c;
    let u = normalize(cross(axis, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 1e-4, 0.0));
    let v = cross(axis, u);
    let q = vec2<f32>(dot(at, u), dot(at, v)) / open;
    let s = length(q);
    if (t <= 0.0 || s >= 1.0) {
        return clear_all;
    }
    // Only what stands before its opening hides it: a doorway's back, behind it, never shows through
    // it, and the floor before it still cuts its foot.
    let lead = GATE_SOFT * radius / abs(dn);
    let before = smoothstep(-lead, lead, ice_room(in.clip.xy, 0.0) - t);
    if (before <= 0.0) {
        return clear_all;
    }
    let seed = g.m1.x * 97.0;
    let time = frame.wind.w * GATE_PACE;
    let tint = puff_tint(g.flags);
    let heart = vec3<f32>(g.m0.y, g.m0.z, g.m1.z);
    // A dark portal's (a shadow's) glow is faint.
    let lit = mix(GATE_DIM.z, 1.0, smoothstep(GATE_DIM.x, GATE_DIM.y, max(max(tint.r, tint.g), tint.b)));
    // How far the ray moves across the tunnel for each step in, the tunnel turned toward the eye so
    // its far end stays in sight, swaying round.
    let m = vec2<f32>(dot(dir, u), dot(dir, v)) / -dn;
    let mid = -vec2<f32>(dot(eye - c, u), dot(eye - c, v)) / max(to * -1.0, 1e-3);
    let away = length(mid) * GATE_DEEP;
    let swing = GATE_SWAY.x * smokes_cs(time * GATE_SWAY.y + seed) / GATE_DEEP;
    let slope = m - mid * (away / (away + GATE_ASIDE)) - swing;
    // Its wall there: how much of its width is left (`k`, 1 at its mouth, 0 where it closes) and
    // where round it, its length bent aside.
    let first = gate_meets(q, slope, 1.0);
    let bend = GATE_BEND * smokes_cs(time * 0.17 + seed * 2.0);
    let bent = q - bend * first * (GATE_DEEP - first) * smoothstep(1.0, 0.6, s);
    let deep = gate_meets(bent, slope, 1.0);
    let k = clamp(1.0 - deep / GATE_DEEP, 1e-3, 1.0);
    let w = bent + slope * deep;
    // A pixel's width over the opening: patterns finer than it fade, never crawl.
    let up = vec3<f32>(frame.view_proj[0].y, frame.view_proj[1].y, frame.view_proj[2].y);
    let foot = 2.0 * t / (length(up) * frame.params.w * open * -dn);
    let fine = smoothstep(1.0, 4.0, k * k / (GATE_LONG * foot * 4.0));

    let angle = atan2(w.y, w.x + 1e-6);
    let along = GATE_LONG * (1.0 / k - 1.0);
    // Toward its edge they curl round it.
    let out = max(s - GATE_CURL.x, 0.0);
    let curl = out * out * GATE_CURL.y;
    let thin = 1.0 + GATE_CURL.z * out / (1.0 - GATE_CURL.x);
    let flow = time * GATE_FLOW;
    let spun = angle + along * GATE_WIND - curl + gate_lap(flow * GATE_WIND + time * GATE_TURN);
    let ring = smokes_cs(spun);
    let n = (gate_value(vec3<f32>(ring * 1.4, (along + flow) * 0.4) + seed) * 2.0
        + gate_value(vec3<f32>(ring * 2.84, (along + flow) * 0.8) + seed + 5.3)) / 3.0;
    let stray = GATE_STRAY.x * sin(along * 1.1 + gate_lap(flow * 1.1) + seed)
        + GATE_STRAY.y * sin(2.0 * angle - along * 0.8 - gate_lap(flow * 0.8) + seed * 3.0);
    let wound = spun + stray;
    let across = angle - along * GATE_WIND * 0.45 + curl * 0.5 - gate_lap(flow * GATE_WIND * 0.45 + time * GATE_TURN * 0.6) + stray;
    let thread = (gate_arm(GATE_ARMS[0].x * wound + seed, GATE_ARMS[0].y * thin) * smoothstep(0.2, 0.6, n) * GATE_ARMS[0].z
        + gate_arm(GATE_ARMS[1].x * (wound + along * 0.12) + seed * 1.7, GATE_ARMS[1].y * thin) * smoothstep(0.75, 0.35, n) * GATE_ARMS[1].z
        + gate_arm(GATE_ARMS[2].x * across + seed * 2.3, GATE_ARMS[2].y * thin) * smoothstep(0.35, 0.65, n) * GATE_ARMS[2].z) * fine;
    let band = gate_arm(along * 6.2831853 / GATE_BAND.y + gate_lap(flow * 6.2831853 / GATE_BAND.y), 30.0) * fine;
    let most = max(max(tint.r, tint.g), tint.b);
    let bright = mix(tint, vec3<f32>(most), GATE_WHITE.x);
    let hot = mix(tint, vec3<f32>(most), GATE_WHITE.y);
    // Its walls and then its filaments thin away toward its edge, sooner where its noise is thin.
    let torn = s + (0.5 - n) * GATE_TORN;
    let held = smoothstep(GATE_THIN.y, GATE_THIN.x, torn) * smoothstep(1.0, 0.8, s);
    let loose = smoothstep(GATE_THIN.w, GATE_THIN.z, torn) * smoothstep(1.0, 0.85, s);
    var light = tint * (GATE_WALL.x + GATE_WALL.y * n * n) * held;
    light += bright * (thread * GATE_THREAD * loose * loose + band * GATE_BAND.x * (0.4 + n) * held);
    // Dashes streaming out along it.
    let turn = ((angle - log(k) * 0.3) / 6.2831853 + 0.5) * GATE_DASHES.x;
    let h = fract(sin((floor(turn) + 1.0) * 127.1 + fract(seed) * 311.7) * 43758.5453);
    let run = fract(-log(k) * 1.4 + time * (0.3 + 0.5 * h) + h * 13.0);
    let dash = smoothstep(0.0, 0.05, run) * smoothstep(0.2, 0.08, run) * smoothstep(0.5, 0.15, abs(fract(turn) - 0.5))
        * max(h - 0.7, 0.0) * 3.3 * smoothstep(0.15, 0.6, k) * held * fine;
    light += bright * dash * GATE_DASHES.y;
    // The light at its far end.
    let end = gate_bell(k / GATE_END.x) + 0.14 * exp(-k / 0.25);
    light += mix(heart, vec3<f32>(max(max(heart.r, heart.g), heart.b)), GATE_END.z * end) * end * GATE_END.y * held;
    // Its veil, nearer than its walls and turning against them, and the lights flying on it.
    let rim = GATE_VEIL.x;
    if (s < rim) {
        let near = gate_meets(q, slope, rim);
        let j = clamp(1.0 - near / GATE_DEEP, 1e-3, 1.0);
        let x = q + slope * near;
        let round = atan2(x.y, x.x + 1e-6);
        let far = GATE_LONG * (1.0 / j - 1.0);
        let mist = gate_value(vec3<f32>(smokes_cs(round - far * 0.8 - time * GATE_TURN * 1.6) * 1.3, (far + flow) * 0.35) + seed + 9.1);
        let wisp = smoothstep(0.5, 0.95, mist) * smoothstep(rim, rim * 0.7, s) * smoothstep(0.1, 0.35, j);
        light = mix(light, mix(tint * 0.2, bright * 0.7, wisp), wisp * GATE_VEIL.y * held);
        let place = vec2<f32>((round - time * 0.12) / 6.2831853 * GATE_LIGHTS.x, (-log(j) + time * 0.26) / GATE_LIGHTS.y);
        let cell = floor(place);
        let lane = cell.x - GATE_LIGHTS.x * floor(cell.x / GATE_LIGHTS.x);
        let o = fract(sin(vec3<f32>(lane * 12.9898 + cell.y * 78.233 + seed) + vec3<f32>(0.0, 1.7, 3.9)) * 43758.5453);
        if (o.x < GATE_LIGHTS.z) {
            let d = (fract(place) - mix(vec2<f32>(0.3), vec2<f32>(0.7), o.yz)) * vec2<f32>(6.2831853 / GATE_LIGHTS.x, GATE_LIGHTS.y);
            let size = mix(0.04, 0.085, fract(o.x * 7.0));
            let y = dot(d, d) / (size * size);
            let shown = smoothstep(rim, rim * 0.85, s) * smoothstep(0.08, 0.3, j);
            light += (hot * exp(-y) + tint * 0.12 / (1.0 + y * 0.6) * smoothstep(12.0, 2.0, y)) * GATE_LIGHTS.w * shown;
        }
    }
    light *= GATE_GLOW * lit;
    let clear = 1.0 - fog_amount(distance(c.xy, frame.camera.xy));
    let hidden = gate_hides(held, max(max(light.r, light.g), light.b)) * before * clear;
    let day = min(tint * gate_daylight(p.cell != 0u) * GATE_DAY * (0.4 + n) * pre_exposure(), vec3<f32>(HDR_MOST)) * held * before * clear;
    return vec4<f32>(additive_light(light * before, 0.0, c) + day, 1.0 - hidden);
}

// The line of glow shown as the portal is seen near edge on, seen from along `e`: its disc's edge
// along its own plane, grown from its middle by `share` both along and across, as tall as it
// is wide at most, in its colour, its wisps drifting along it. Its light, pre-exposed, and how much
// of what is behind it shows through.
fn gate_line(in: PuffOut, e: vec3<f32>, share: f32) -> vec4<f32> {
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
    let t = dot(c - eye, e) / dn;
    let q = eye + dir * t - c;
    let y = dot(q, d) / radius;
    let x = dot(q, cross(d, e));
    let reach = GATE_LINE.x * smoothstep(0.0, 1.0, share);
    if (t <= 0.0 || reach <= 1e-3 || abs(y) > reach * 1.15) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Only what stands before it hides it, so the floor still cuts its foot.
    let lead = GATE_SOFT * radius;
    let before = smoothstep(-lead, lead, ice_room(in.clip.xy, 0.0) - t);
    if (before <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Narrowing and fading toward its ends as its disc does, its wisps drawn along it toward its middle.
    let span = sqrt(max(1.0 - (y / reach) * (y / reach), 0.0));
    let wide = max(half * mix(0.35, 1.0, span), 1e-3);
    let n = gate_fbm3(vec3<f32>((abs(y) + time * GATE_DRIFT) * GATE_CELLS * 1.5, x / radius * 4.0, seed));
    let band = exp(-(x * x) / (wide * wide)) * smoothstep(reach * 1.15, reach * 0.45, abs(y));
    let amount = band * (0.45 + 0.9 * n) * smoothstep(0.0, 0.3, share);
    let light = tint * GATE_LINE.z * GATE_GLOW * lit * amount * before;
    return vec4<f32>(additive_light(light, 0.0, c), 1.0 - GATE_LINE.w * amount * before);
}

// The portal of the run `in` draws: its light, pre-exposed and premultiplied, and how much of
// what is behind it shows through. Flat in its doorway along the portal's own facing, its tunnel
// running away from whichever side the eye is on, it holds still as the eye moves; seen near edge on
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
        let a = gate_layer(in, own);
        light += a.rgb * flat_share;
        hidden += (1.0 - a.a) * flat_share;
    }
    if (flat_share < 1.0) {
        let b = gate_line(in, e, 1.0 - flat_share);
        light += b.rgb;
        hidden = 1.0 - (1.0 - hidden) * b.a;
    }
    return vec4<f32>(light * strength, 1.0 - hidden * strength);
}
