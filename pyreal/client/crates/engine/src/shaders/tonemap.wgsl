// The tone map: the HDR target with its bloom, exposed and through a tone curve, to the output.
// The neutral curve leaves the low and middle range as it is, so the dats' pictures keep their
// colours, and rolls off only the highlights; ACES (render-hifi's fit) and AgX are the filmic
// ones.

@group(1) @binding(0) var hdr: texture_2d<f32>;
@group(1) @binding(1) var bloom: texture_2d<f32>;
@group(1) @binding(2) var lin: sampler;
// [0] the exposure in force (the auto-exposure's).
@group(1) @binding(3) var<storage, read> exposure: array<f32, 4>;
// For the highlights: the depth, and each pixel's object plus one.
@group(1) @binding(4) var t_depth: texture_depth_2d;
@group(1) @binding(5) var t_objects: texture_2d<u32>;
// For the rings: each pixel's surface bits (alpha), which mark what moves.
@group(1) @binding(6) var t_surface: texture_2d<f32>;
// For the navigation marks: each pixel's material id, which marks what grows on the ground.
@group(1) @binding(7) var t_ids: texture_2d<u32>;

// The selected object's outline and target ring, and the hovered one's outline.
// How many times stronger the bloom is in the dark (an exposure from the second to the third,
// log2): glows, lamps and a life stone's crystal halo against the night.
const NIGHT_BLOOM: vec3<f32> = vec3<f32>(3.3333333, 3.0, 8.0);

const SELECTED: vec3<f32> = vec3<f32>(1.0, 0.78, 0.25);
const HOVERED: vec3<f32> = vec3<f32>(0.85, 0.9, 1.0);

// How much of an outline in `colour` pixel `px` takes for object `id` (plus one): the pixels
// round it that are the object while it is not, within two pixels.
fn outline(px: vec2<i32>, id: u32) -> f32 {
    let here = textureLoad(t_objects, px, 0).r;
    let top = vec2<i32>(frame.params.zw) - vec2<i32>(1);
    var near = 0.0;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let q = clamp(px + vec2<i32>(x, y), vec2<i32>(0), top);
            if (textureLoad(t_objects, q, 0).r == id) {
                let r = length(vec2<f32>(f32(x), f32(y)));
                near = max(near, clamp(2.6 - r, 0.0, 1.0));
            }
        }
    }
    if (here == id) {
        return 0.0;
    }
    return near;
}

// Object `id` (plus one) over pixel `px` brightened a little in `colour`: its own shading kept, so
// a dark object is not washed flat.
fn lift(m: vec3<f32>, px: vec2<i32>, id: u32, colour: vec3<f32>, share: f32) -> vec3<f32> {
    if (textureLoad(t_objects, px, 0).r != id) {
        return m;
    }
    return m * (vec3<f32>(1.0) + colour * share);
}

// The world point under pixel `p` at depth `d`.
fn world_at(p: vec2<f32>, d: f32) -> vec3<f32> {
    let ndc = vec2<f32>(p.x / frame.params.z * 2.0 - 1.0, 1.0 - p.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
    return h.xyz / h.w;
}

// The step to the world point one pixel along `step` from `w`, taken to whichever side lies on
// the same surface (the shorter one), so a silhouette's edge doesn't bend it.
fn surface_step(px: vec2<i32>, p: vec2<f32>, w: vec3<f32>, step: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(t_depth)) - 1;
    let a = clamp(px + step, vec2<i32>(0), last);
    let b = clamp(px - step, vec2<i32>(0), last);
    let to_a = world_at(p + vec2<f32>(step), textureLoad(t_depth, a, 0)) - w;
    let to_b = w - world_at(p - vec2<f32>(step), textureLoad(t_depth, b, 0));
    return select(to_b, to_a, dot(to_a, to_a) < dot(to_b, to_b));
}

// Whether pixel `px` is of something that moves: a creature, a person, or any server object
// such as a sign, a door or a chest. A ring lies on the ground, never on one of these.
fn moves(px: vec2<i32>) -> bool {
    return (u32(textureLoad(t_surface, px, 0).a * 255.0 + 0.5) & G_MOVES) != 0u;
}

// How much a ring round `c` may lie on the world point `w`, whose surface steps a pixel across and
// down are `sx` and `sy`: none on walls and the sides of things (steeper than about 60 degrees),
// none on a floor above or below, or a table top.
fn ground_share(w: vec3<f32>, c: vec3<f32>, slack: f32, sx: vec3<f32>, sy: vec3<f32>) -> f32 {
    let up = abs(normalize(cross(sx, sy)).z);
    let level = smoothstep(0.42, 0.55, up);
    if (level <= 0.0) {
        return 0.0;
    }
    // As high or low as the slope under it climbs from the middle, so steep hillsides keep it,
    // and a stair's rise on flat treads.
    let climb = sqrt(max(1.0 - up * up, 0.0)) / up;
    if (abs(w.z - c.z) > slack + length(w.xy - c.xy) * (climb + 0.35)) {
        return 0.0;
    }
    return level;
}

// The highlight's ring, as the gamepad's and the selection marker's art draw it: a fine warm line
// in a soft glow that breathes, four stars on it turning once in 8 s, and a dashed inner ring
// turning back once in 12 s. Each period divides a day, so the clock's wrap does not jump.
const HL_CORE: vec3<f32> = vec3<f32>(1.0, 0.93, 0.72);
const HL_GLOW: vec3<f32> = vec3<f32>(0.95, 0.66, 0.22);
const HL_STAR_TURN: f32 = 8.0;
const HL_DASH_TURN: f32 = 12.0;
const HL_BREATH: f32 = 1.6;

// A four-point star, `u` along the ring and `v` across it.
fn hl_star(u: f32, v: f32, long: f32, thin: f32) -> f32 {
    return max(exp(-abs(u) / thin - abs(v) / long), exp(-abs(v) / thin - abs(u) / long));
}

// How a pixel's step moves a point `a` (in ring radii) out from the middle, and along: from its
// steps a pixel across and down, `ax` and `ay`.
fn hl_steps(a: vec2<f32>, ax: vec2<f32>, ay: vec2<f32>) -> vec2<f32> {
    let n = a / max(length(a), 1e-4);
    return vec2<f32>(clamp(abs(dot(n, ax)) + abs(dot(n, ay)), 0.001, 0.2),
                     clamp(length(ax) + length(ay), 0.001, 0.3));
}

// The highlight's ring at `a` (in ring radii about its middle) at time `t`, `f` its pixel steps
// (`hl_steps`): x its line and stars, y its glow, z the faint shade under it.
fn hl_ring(a: vec2<f32>, f: vec2<f32>, t: f32) -> vec3<f32> {
    let tau = 6.2831853;
    let breathe = 1.0 + 0.03 * sin(t * tau / HL_BREATH);
    let rr = length(a) / breathe;
    let lw = max(0.006, 0.7 * f.x);
    let d1 = abs(rr - 1.0);
    var core = 1.0 - smoothstep(lw, lw + f.x, d1);
    var glow = exp(-d1 / (0.025 + 1.5 * f.x)) * 0.55;
    let turn = fract(t / HL_STAR_TURN) * tau;
    for (var k = 0; k < 4; k++) {
        let ang = turn + f32(k) * tau / 4.0;
        let dir = vec2<f32>(cos(ang), sin(ang));
        let rel = a - dir * breathe;
        let v = dot(rel, dir);
        let u = dot(rel, vec2<f32>(-dir.y, dir.x));
        core = max(core, hl_star(u, v, 0.07 + 1.5 * f.y, 0.006 + 0.4 * f.y));
        glow = max(glow, exp(-length(rel) / (0.05 + f.y)) * 0.7);
    }
    let back = -fract(t / HL_DASH_TURN) * tau;
    let d2 = abs(rr - 0.84);
    let seg = fract((atan2(a.y, a.x) - back) / (tau / 8.0));
    let dash = smoothstep(0.06, 0.12, seg) * (1.0 - smoothstep(0.82, 0.88, seg));
    core = max(core, (1.0 - smoothstep(0.6 * lw, 0.6 * lw + f.x, d2)) * dash * 0.6);
    glow = max(glow, exp(-d2 / (0.015 + f.x)) * dash * 0.25);
    return vec3<f32>(core, glow, exp(-d1 / (0.05 + 2.0 * f.x)) * 0.18);
}

// `light` (x line, y glow, z shade, in a ring's share) laid over `m` as the screen shows it:
// shaded, then the line in `core` and the glow in `glow` screened over.
fn hl_over(m: vec3<f32>, light: vec3<f32>, core: vec3<f32>, glow: vec3<f32>) -> vec3<f32> {
    var shown = pow(max(m, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    shown = shown * (1.0 - light.z);
    let c = min(light.x, 1.0);
    let l = core * c + glow * min(light.y, 1.0) * (1.0 - c);
    shown = shown + l * (vec3<f32>(1.0) - min(shown, vec3<f32>(1.0)));
    return pow(shown, vec3<f32>(2.2));
}

// The target ring under the selected object, round its feet: the highlight's ring, turning.
fn ring(px: vec2<i32>, p: vec2<f32>) -> vec3<f32> {
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0 || textureLoad(t_objects, px, 0).r == frame.select.x || moves(px)) {
        return vec3<f32>(0.0);
    }
    let w = world_at(p, d);
    let c = frame.ring;
    let r = max(c.w, 0.05);
    let sx = surface_step(px, p, w, vec2<i32>(1, 0));
    let sy = surface_step(px, p, w, vec2<i32>(0, 1));
    let share = ground_share(w, c.xyz, 0.25 + c.w * 0.1, sx, sy);
    if (share <= 0.0) {
        return vec3<f32>(0.0);
    }
    let a = (w.xy - c.xy) / r;
    return hl_ring(a, hl_steps(a, sx.xy / r, sy.xy / r), frame.sun_light.w) * share;
}

// How far `q` stands outside the edge from `a` to `b` of a shape wound anticlockwise.
fn outside_edge(q: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return dot(q - a, normalize(vec2<f32>(b.y - a.y, a.x - b.x)));
}

// The waypoint's ring round its middle, the object it rings left bare: the highlight's ring with
// an arrowhead on its rim the way to the waypoint, outlined in light, its tip easing out and back.
// x its line, y its glow, z the shade under it.
fn waypoint_ring(px: vec2<i32>, p: vec2<f32>) -> vec3<f32> {
    let c = frame.waypoint;
    if (c.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let d = textureLoad(t_depth, px, 0);
    let around = bitcast<u32>(frame.waypoint_way.z);
    if (d <= 0.0 || (around != 0u && textureLoad(t_objects, px, 0).r == around) || moves(px)) {
        return vec3<f32>(0.0);
    }
    let w = world_at(p, d);
    let sx = surface_step(px, p, w, vec2<i32>(1, 0));
    let sy = surface_step(px, p, w, vec2<i32>(0, 1));
    let level = ground_share(w, c.xyz, 0.4, sx, sy);
    if (level <= 0.0) {
        return vec3<f32>(0.0);
    }
    // In the way's own frame: along it, and across it to the left.
    let way = frame.waypoint_way.xy;
    let side = vec2<f32>(-way.y, way.x);
    let q = (w.xy - c.xy) / c.w;
    let a = vec2<f32>(dot(q, way), dot(q, side));
    let f = hl_steps(a, vec2<f32>(dot(sx.xy, way), dot(sx.xy, side)) / c.w,
                     vec2<f32>(dot(sy.xy, way), dot(sy.xy, side)) / c.w);
    let t = frame.sun_light.w;
    var light = hl_ring(a, f, t);
    let reach = 0.05 * sin(t * 6.2831853 / HL_BREATH);
    let tip = vec2<f32>(1.48 + reach, 0.0);
    let left = vec2<f32>(0.98, 0.26);
    let right = vec2<f32>(0.98, -0.26);
    let arrow = max(max(outside_edge(a, right, tip), outside_edge(a, tip, left)),
                    outside_edge(a, left, right));
    let lw = max(0.006, 0.7 * f.x);
    let inside = 1.0 - smoothstep(-f.y * 0.5, f.y * 0.5, arrow);
    light.x = max(light.x, 1.0 - smoothstep(lw, lw + f.y * 0.7, abs(arrow)));
    light.y = max(light.y, max(inside * 0.4, exp(-max(arrow, 0.0) / (0.03 + f.y)) * 0.5));
    light.z = max(light.z, inside * 0.25);
    return light * level;
}

// The navigation marks (renderer.rs's `NavMarks`): a ring on the ground at each of a route's points
// in its own colour, the highlight's turning ring at the point walked to next, a picture inside for
// what the point does, and a dashed trail on the ground between points that follow each other,
// flowing the way the route runs.
const NAV_MARKS: u32 = 128u;
const NAV_GROUP: u32 = 8u;
const NAV_NEXT: u32 = 0x100u;
const NAV_JOINED: u32 = 0x200u;
// The trail lies on the land under it (a long guide line outdoors), not along the line between
// its ends.
const NAV_DRAPED: u32 = 0x400u;
// How far past its rim a mark is looked for, in its radii, and how wide its trail runs, metres.
const NAV_REACH: f32 = 1.6;
const NAV_TRAIL: f32 = 0.07;
// The trail's dashes: their length, metres, and how fast they flow along it, metres a second.
const NAV_DASH: f32 = 1.2;
const NAV_FLOW: f32 = 0.6;

// The highest over the ground a plant a mark shows through stands, and the farthest behind it
// along the view the ground may lie, metres; how much of the mark shows at its root and its top.
const NAV_GROWTH_TOP: f32 = 1.6;
const NAV_GROWTH_DEPTH: f32 = 3.0;
const NAV_VEIL: vec2<f32> = vec2<f32>(0.9, 0.6);

// Whether pixel `px` is of what grows on the ground: grass, a flower, a stone among them, a
// cover plant, or an outdoor plant's leaves. A mark on the ground under it shows through it.
fn growth(px: vec2<i32>) -> bool {
    if ((textureLoad(t_ids, px, 0).r & ID_GROWTH) != 0u) {
        return true;
    }
    let bits = u32(textureLoad(t_surface, px, 0).a * 255.0 + 0.5);
    return (bits & G_FOLIAGE) != 0u && (bits & (G_TERRAIN | G_WATER | G_INDOOR)) == 0u;
}

// The view through growth at `w` (`dir` from the eye) on to the ground's plane through `c` facing
// `up`: where it meets it, and how much of a mark there shows through (w; none where the plant
// stands too high over it or the ground lies too far behind).
fn under_growth(w: vec3<f32>, dir: vec3<f32>, c: vec3<f32>, up: vec3<f32>) -> vec4<f32> {
    return under_growth_to(w, dir, c, up, NAV_GROWTH_DEPTH);
}

// `under_growth` with the ground at most `depth` metres behind the plant.
fn under_growth_to(w: vec3<f32>, dir: vec3<f32>, c: vec3<f32>, up: vec3<f32>, depth: f32) -> vec4<f32> {
    let h = dot(w - c, up);
    let down = -dot(dir, up);
    if (h < -0.1 || h > NAV_GROWTH_TOP || down < 1e-3 || h / down > depth) {
        return vec4<f32>(0.0);
    }
    let veil = mix(NAV_VEIL.x, NAV_VEIL.y, smoothstep(0.0, 0.8, h));
    return vec4<f32>(w + dir * (h / down), veil);
}

// The step to the ground's plane through `c` facing `up` one pixel along `step` from `g`, the
// plane's own point under pixel `p` at depth `d`.
fn plane_step(p: vec2<f32>, d: f32, g: vec3<f32>, c: vec3<f32>, up: vec3<f32>,
              step: vec2<f32>) -> vec3<f32> {
    let eye = frame.camera.xyz;
    let dir = world_at(p + step, d) - eye;
    let along = dot(dir, up);
    if (abs(along) < 1e-6) {
        return vec3<f32>(0.0);
    }
    return eye + dir * (dot(c - eye, up) / along) - g;
}

// How the land rises at `p`, metres a metre east and north, on retail's triangles; level with no
// land loaded.
fn land_rise(p: vec2<f32>) -> vec2<f32> {
    if (!has_land()) {
        return vec2<f32>(0.0);
    }
    let q = (p - frame.land.xy) / LAND_CELL;
    let c = vec2<i32>(floor(q));
    let f = clamp(q - floor(q), vec2<f32>(0.0), vec2<f32>(1.0));
    let a = land_vertex(c);
    let h = vec4<f32>(a.height, land_vertex(c + vec2<i32>(1, 0)).height,
                      land_vertex(c + vec2<i32>(0, 1)).height,
                      land_vertex(c + vec2<i32>(1, 1)).height);
    return triangles_slope((a.word & LW_SW_TO_NE) != 0u, h, f) / LAND_CELL;
}

// The ground's plane a ring lies on, the land rising `rise` (`land_rise`) under it.
fn ring_up(rise: vec2<f32>) -> vec3<f32> {
    return normalize(vec3<f32>(-rise, 1.0));
}

// The ground's plane a trail from `a` to `b` lies on: rising along it as its ends do, and across
// it as the land under it rises (`rise`).
fn trail_up(a: vec3<f32>, b: vec3<f32>, rise: vec2<f32>) -> vec3<f32> {
    let along = b - a;
    let side = vec2<f32>(-along.y, along.x);
    if (dot(side, side) < 1e-8) {
        return ring_up(rise);
    }
    let s = normalize(side);
    let across = vec3<f32>(s, dot(rise, s));
    return normalize(cross(along, across));
}

// How far `q` lies from the segment from `a` to `b`.
fn segment_distance(q: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(q - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
    return length(q - a - ab * t);
}

// How far `a` (in ring radii, north up) lies from the lines of picture `glyph` (renderer.rs's
// `nav_glyph` codes), a jump's facing `heading` (radians clockwise from north).
fn nav_glyph_distance(a: vec2<f32>, glyph: u32, heading: f32) -> f32 {
    switch glyph {
        case 1u: {
            // Two bars, side by side.
            let bar = vec2<f32>(abs(abs(a.x) - 0.16), max(abs(a.y) - 0.26, 0.0));
            return length(bar);
        }
        case 2u: {
            // A diamond.
            return abs(abs(a.x) + abs(a.y) - 0.42) * 0.7071;
        }
        case 3u: {
            // A ring round a dot.
            return min(abs(length(a) - 0.42), max(length(a) - 0.1, 0.0));
        }
        case 4u: {
            // A chevron the way it leaps.
            let way = vec2<f32>(sin(heading), cos(heading));
            let side = vec2<f32>(-way.y, way.x);
            let q = vec2<f32>(dot(a, way), dot(a, side));
            return min(segment_distance(q, vec2<f32>(-0.2, 0.36), vec2<f32>(0.3, 0.0)),
                       segment_distance(q, vec2<f32>(0.3, 0.0), vec2<f32>(-0.2, -0.36)));
        }
        case 5u: {
            // A square.
            return abs(max(abs(a.x), abs(a.y)) - 0.36);
        }
        case 6u: {
            // Three dots in a row.
            let x = a.x - clamp(round(a.x / 0.26), -1.0, 1.0) * 0.26;
            return max(length(vec2<f32>(x, a.y)) - 0.07, 0.0);
        }
        default: {
            // A dot.
            return max(length(a) - 0.14, 0.0);
        }
    }
}

// A plain mark's ring at `a` (in ring radii), `f` its pixel steps (`hl_steps`): a line in a soft
// glow with a faint wash inside, still. x its line, y its glow, z the faint shade under it.
fn nav_plain_ring(a: vec2<f32>, f: vec2<f32>, weight: f32) -> vec3<f32> {
    let rr = length(a);
    let lw = max(0.01, 0.9 * f.x) * weight;
    let d1 = abs(rr - 1.0);
    let core = 1.0 - smoothstep(lw, lw + f.x, d1);
    let wash = (1.0 - smoothstep(0.9, 1.0, rr)) * 0.14;
    let glow = max(exp(-d1 / (0.03 + 1.5 * f.x)) * 0.5, wash);
    return vec3<f32>(core, glow, exp(-d1 / (0.05 + 2.0 * f.x)) * 0.18);
}

// A line weight from its sixty-fourths (renderer.rs's `nav_weight`); none given is the usual.
fn nav_weight(bits: u32) -> f32 {
    if (bits == 0u) {
        return 1.0;
    }
    return f32(bits) / 64.0;
}

// The land's height under render-space `p` on retail's triangles, or `fallback` off the land
// field.
fn nav_land(p: vec2<f32>, fallback: f32) -> f32 {
    let q = (p - frame.land.xy) / LAND_CELL;
    if (!has_land() || any(q < vec2<f32>(0.0)) || any(q > frame.land.zw - 1.0)) {
        return fallback;
    }
    return land_height(p).x;
}

// What of the navigation marks pixel `px` takes: rgb its light (x line, y glow, z shade, as
// `hl_ring` gives) and the colour it is drawn in, packed in w; none (zero light) off them.
struct NavLit {
    light: vec3<f32>,
    colour: u32,
}

fn nav_marks(px: vec2<i32>, p: vec2<f32>) -> NavLit {
    var lit = NavLit(vec3<f32>(0.0), 0u);
    let n = min(frame.nav_count.x, NAV_MARKS);
    if (n == 0u) {
        return lit;
    }
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0 || moves(px)) {
        return lit;
    }
    let w = world_at(p, d);
    // Over grass and low plants each mark is looked for on its own ground behind them, so it
    // shows through them; walls, trunks and the land itself still hide it.
    let grown = growth(px);
    let surface = u32(textureLoad(t_surface, px, 0).a * 255.0 + 0.5);
    let laid = (surface & (G_TERRAIN | G_WATER)) != 0u;
    let dir = normalize(w - frame.camera.xyz);
    // The nearest mark within its reach, in its radii, and the nearest trail, in metres; the
    // heights checked loosely here, and by the ground under them below. Each with the point it
    // lies on and how much of it shows.
    var ring = -1;
    var ring_d = NAV_REACH * NAV_REACH;
    var ring_w = vec4<f32>(w, 1.0);
    var trail = -1;
    var trail_d = 1.0;
    var trail_c = vec3<f32>(0.0);
    var trail_s = 0.0;
    var trail_w = vec4<f32>(w, 1.0);
    // Over growth only the marks near enough to show through it are laid on their ground, tilted
    // as the land under the plant rises, read once a pixel.
    let near = NAV_GROWTH_DEPTH + 0.5;
    var rise = vec2<f32>(0.0);
    var risen = false;
    for (var g = 0u; g * NAV_GROUP < n; g++) {
        let group = frame.nav_groups[g];
        if (length(w.xy - group.xy) > group.z + group.w * NAV_REACH + max(near, 1.0)) {
            continue;
        }
        for (var i = g * NAV_GROUP; i < min(n, (g + 1u) * NAV_GROUP); i++) {
            let m = frame.nav[i];
            var at = vec4<f32>(w, 1.0);
            if (grown) {
                at = vec4<f32>(0.0);
                if (m.w > 0.0 && length(w.xy - m.xy) < m.w * NAV_REACH + near) {
                    if (!risen) {
                        rise = land_rise(w.xy);
                        risen = true;
                    }
                    at = under_growth(w, dir, m.xyz, ring_up(rise));
                }
            }
            let q = (at.xy - m.xy) / max(m.w, 0.05);
            let r2 = dot(q, q);
            if (m.w > 0.0 && at.w > 0.0 && r2 < ring_d && abs(at.z - m.z) < 3.0 + m.w) {
                ring_d = r2;
                ring = i32(i);
                ring_w = at;
            }
            if (i > 0u && (frame.nav_style[i].y & NAV_JOINED) != 0u) {
                let a = frame.nav[i - 1u];
                let draped = (frame.nav_style[i].y & NAV_DRAPED) != 0u;
                let ab = m.xy - a.xy;
                let len = length(ab);
                var on = vec4<f32>(w, 1.0);
                if (grown) {
                    on = vec4<f32>(0.0);
                    let u = clamp(dot(w.xy - a.xy, ab) / max(len * len, 1e-6), 0.0, 1.0);
                    let by = a.xy + ab * u;
                    if (length(w.xy - by) < near) {
                        if (!risen) {
                            rise = land_rise(w.xy);
                            risen = true;
                        }
                        if (draped) {
                            let ground = vec3<f32>(by, nav_land(by, mix(a.z, m.z, u)));
                            on = under_growth(w, dir, ground, ring_up(rise));
                        } else {
                            on = under_growth(w, dir, mix(a.xyz, m.xyz, u), trail_up(a.xyz, m.xyz, rise));
                        }
                    }
                }
                let t = clamp(dot(on.xy - a.xy, ab) / max(len * len, 1e-6), 0.0, 1.0);
                var c = mix(a.xyz, m.xyz, t);
                let off = length(on.xy - c.xy);
                if (on.w <= 0.0 || off >= trail_d) {
                    continue;
                }
                // A draped trail lies on the drawn ground or water itself, and over growth on the land.
                if (draped && laid && !grown) {
                    c.z = on.z;
                } else if (draped) {
                    c.z = nav_land(c.xy, c.z);
                }
                if (abs(on.z - c.z) < 3.0) {
                    trail_d = off;
                    trail = i32(i);
                    trail_c = c;
                    trail_s = t * len;
                    trail_w = on;
                }
            }
        }
    }
    if (ring < 0 && trail < 0) {
        return lit;
    }
    var sx = vec3<f32>(0.0);
    var sy = vec3<f32>(0.0);
    if (!grown) {
        sx = surface_step(px, p, w, vec2<i32>(1, 0));
        sy = surface_step(px, p, w, vec2<i32>(0, 1));
    }
    let clock = frame.sun_light.w;
    if (ring >= 0) {
        let m = frame.nav[ring];
        let style = frame.nav_style[ring];
        let g = ring_w.xyz;
        if (grown) {
            let up = ring_up(rise);
            sx = plane_step(p, d, g, m.xyz, up, vec2<f32>(1.0, 0.0));
            sy = plane_step(p, d, g, m.xyz, up, vec2<f32>(0.0, 1.0));
        }
        let share = ground_share(g, m.xyz, 0.6 + m.w * 0.1, sx, sy) * ring_w.w;
        if (share > 0.0) {
            let a = (g.xy - m.xy) / m.w;
            let f = hl_steps(a, sx.xy / m.w, sy.xy / m.w);
            var light: vec3<f32>;
            if ((style.y & NAV_NEXT) != 0u) {
                light = hl_ring(a, f, clock);
            } else {
                light = nav_plain_ring(a, f, nav_weight(style.w & 0xFFFFu));
            }
            let lw = max(0.012, 0.9 * f.x) * nav_weight(style.w & 0xFFFFu);
            let gd = nav_glyph_distance(a, style.y & 0xFFu, bitcast<f32>(style.z));
            light.x = max(light.x, 1.0 - smoothstep(lw, lw + f.x, gd));
            light.y = max(light.y, exp(-gd / (0.03 + f.x)) * 0.45);
            lit = NavLit(light * share, style.x);
        }
    }
    if (trail >= 0) {
        let b = frame.nav[trail];
        let a = frame.nav[trail - 1];
        let g = trail_w.xyz;
        if (grown) {
            var up = trail_up(a.xyz, b.xyz, rise);
            if ((frame.nav_style[trail].y & NAV_DRAPED) != 0u) {
                up = ring_up(rise);
            }
            sx = plane_step(p, d, g, trail_c, up, vec2<f32>(1.0, 0.0));
            sy = plane_step(p, d, g, trail_c, up, vec2<f32>(0.0, 1.0));
        }
        // Not over the rings at its ends.
        let clear = min(length(g.xy - a.xy) / max(a.w, 0.001),
                        length(g.xy - b.xy) / max(b.w, 0.001));
        let share = ground_share(g, trail_c, 0.6, sx, sy) * smoothstep(1.1, 1.4, clear)
            * trail_w.w;
        if (share > 0.0) {
            // One pixel's reach across the line, so ground seen at a slant far off doesn't widen it.
            let ab = b.xy - a.xy;
            let across = vec2<f32>(-ab.y, ab.x) / max(length(ab), 1e-6);
            let px_m = clamp(length(vec2<f32>(dot(across, sx.xy), dot(across, sy.xy))), 0.001, 2.0);
            let half = max(NAV_TRAIL, 0.75 * px_m) * nav_weight(frame.nav_style[trail].w >> 16u);
            let core = 1.0 - smoothstep(half, half + px_m, trail_d);
            let started = f32((frame.nav_style[trail].y >> 16u) & 0xFFu) / 256.0;
            let phase = fract((trail_s - clock * NAV_FLOW) / NAV_DASH + started);
            let dash = smoothstep(0.0, 0.08, phase) * (1.0 - smoothstep(0.55, 0.63, phase));
            let light = vec3<f32>(core * dash, exp(-trail_d / (half * 3.0 + px_m)) * 0.35,
                                  (1.0 - smoothstep(half, half * 4.0 + px_m, trail_d)) * 0.15)
                * share;
            if (light.x + light.y > lit.light.x + lit.light.y) {
                lit = NavLit(light, frame.nav_style[trail].x);
            }
        }
    }
    return lit;
}

// The range rings round the player: the radar's own dotted rings laid on the land and its water, in
// a deeper gold than the radar's, which is white on grass. The line's half width, metres, which keeps a least width in pixels far off, and
// how long a dot and the gap after it are.
const RANGE_COLOUR: vec3<f32> = vec3<f32>(0.93, 0.74, 0.36);
const RANGE_LINE: f32 = 0.06;
const RANGE_DOT: f32 = 0.55;

// How much of the pixel is a range ring's.
fn range_rings(px: vec2<i32>, p: vec2<f32>) -> f32 {
    let c = frame.range;
    if (max(c.z, c.w) <= 0.0) {
        return 0.0;
    }
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0 || moves(px)) {
        return 0.0;
    }
    let grown = growth(px);
    let bits = u32(textureLoad(t_surface, px, 0).a * 255.0 + 0.5);
    if (!grown && (bits & (G_TERRAIN | G_WATER)) == 0u) {
        return 0.0;
    }
    let w = world_at(p, d);
    let near = abs(vec2<f32>(length(w.xy - c.xy)) - c.zw) - c.zw * 0.25;
    if (min(near.x, near.y) > 4.0) {
        return 0.0;
    }
    // Over grass and low plants it is looked for on the land behind them, so it shows through.
    var g = vec4<f32>(w, 1.0);
    var sx = vec3<f32>(0.0);
    var sy = vec3<f32>(0.0);
    if (grown) {
        let up = ring_up(land_rise(w.xy));
        let ground = vec3<f32>(w.xy, nav_land(w.xy, w.z));
        // Far off, seen at a slant, the land lies farther behind a plant.
        let view = w - frame.camera.xyz;
        let far = length(view);
        g = under_growth_to(w, view / far, ground, up, max(NAV_GROWTH_DEPTH, 0.2 * far));
        if (g.w <= 0.0) {
            return 0.0;
        }
        sx = plane_step(p, d, g.xyz, ground, up, vec2<f32>(1.0, 0.0));
        sy = plane_step(p, d, g.xyz, ground, up, vec2<f32>(0.0, 1.0));
    } else {
        sx = surface_step(px, p, w, vec2<i32>(1, 0));
        sy = surface_step(px, p, w, vec2<i32>(0, 1));
    }
    let q = g.xy - c.xy;
    let out = q / max(length(q), 1e-4);
    // The ring nearest this far out.
    let reach = length(q);
    let radius = select(c.w, c.z, c.z > 0.0 && abs(reach - c.z) < abs(reach - c.w));
    if (radius <= 0.0) {
        return 0.0;
    }
    // How far out from the middle a pixel's step goes, and how far round.
    let along = vec2<f32>(-out.y, out.x);
    let px_m = clamp(length(vec2<f32>(dot(out, sx.xy), dot(out, sy.xy))), 0.001, radius * 0.1);
    let px_s = clamp(length(vec2<f32>(dot(along, sx.xy), dot(along, sy.xy))), 0.001, RANGE_DOT);
    let half = max(RANGE_LINE, 0.6 * px_m);
    let line = 1.0 - smoothstep(half, half + px_m, abs(reach - radius));
    // A whole number of dots round it, run together where they are finer than the pixels.
    let dots = max(floor(6.2831853 * radius / RANGE_DOT), 1.0);
    let at = abs(fract(atan2(q.y, q.x) / 6.2831853 * dots) - 0.5) * RANGE_DOT;
    let dot_on = smoothstep(-0.5, 0.5, (0.25 * RANGE_DOT - at) / px_s);
    let share = mix(dot_on, 0.5, smoothstep(0.3, 0.6, px_s / RANGE_DOT));
    return line * share * g.w * frame.range_look.x;
}

// The land's passability (renderer.rs's `LandShade`): each triangle of the original land in its
// grid coloured by its kind, ground a body can't cross with a more opaque rim where it meets
// ground it can, laid on whatever ground or water is drawn there, so it lies on the smoothed
// ground while the kinds come from the original.
// A triangle's corners as steps from its cell's south-west corner (navigation's
// `triangle_corners`): split south-west to north-east, its first then its second, then split the
// other way.
const LAND_CORNERS: array<vec2<f32>, 12> = array<vec2<f32>, 12>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0),
);
// The rim's width, metres, at the least.
const LAND_RIM: f32 = 0.3;
const LAND_STEEP: u32 = 3u;

fn land_colour(i: u32) -> u32 {
    return frame.passing_colours[i / 4u][i % 4u];
}

// How far below and above a trap zone's middle it colours a surface, metres.
const TRAP_BELOW: f32 = 1.0;
const TRAP_ABOVE: f32 = 1.5;
// The least a surface's normal points up for a trap zone to colour it (about 60 degrees of slope).
const TRAP_FLOOR: f32 = 0.5;
// How near another zone's edge counts as touching it, metres: neighbouring cells' floors meet
// with no rim between them.
const TRAP_TOUCH: f32 = 0.1;

// How far inside trap zone `i` (the circles first, then the hazard floors' boxes) the level point
// `q` at height `z` lies, metres; less than nothing outside it or away from its height.
fn trap_inside(i: u32, circles: u32, q: vec2<f32>, z: f32) -> f32 {
    if (i < circles) {
        let t = frame.passing_traps[i];
        if (z - t.z < -TRAP_BELOW || z - t.z > TRAP_ABOVE) {
            return -1e9;
        }
        return t.w - length(q - t.xy);
    }
    let lo = frame.passing_floors[(i - circles) * 2u].xyz;
    let hi = frame.passing_floors[(i - circles) * 2u + 1u].xyz;
    if (z - lo.z < -TRAP_BELOW || z - hi.z > TRAP_ABOVE) {
        return -1e9;
    }
    let d = min(q - lo.xy, hi.xy - q);
    return min(d.x, d.y);
}

// The point of trap zone `i`'s edge nearest `q` inside it (xy), how far along that edge it lies
// (z), and the edge's length round (w, 0 for a box's straight side).
fn trap_edge(i: u32, circles: u32, q: vec2<f32>) -> vec4<f32> {
    if (i < circles) {
        let t = frame.passing_traps[i];
        let v = q - t.xy;
        let round_it = 6.2831853 * t.w;
        let at = t.xy + v * (t.w / max(length(v), 1e-4));
        return vec4<f32>(at, (atan2(v.y, v.x) / 6.2831853 + 0.5) * round_it, round_it);
    }
    let lo = frame.passing_floors[(i - circles) * 2u].xy;
    let hi = frame.passing_floors[(i - circles) * 2u + 1u].xy;
    let d = vec4<f32>(q.x - lo.x, hi.x - q.x, q.y - lo.y, hi.y - q.y);
    let m = min(min(d.x, d.y), min(d.z, d.w));
    if (m == d.x) {
        return vec4<f32>(lo.x, q.y, q.y, 0.0);
    }
    if (m == d.y) {
        return vec4<f32>(hi.x, q.y, q.y, 0.0);
    }
    if (m == d.z) {
        return vec4<f32>(q.x, lo.y, q.x, 0.0);
    }
    return vec4<f32>(q.x, hi.y, q.x, 0.0);
}

// The trap zones' colour at world point `w` of pixel `px` and how much of it shows; none outside
// them or on walls. Zones that overlap or touch are drawn as one, with the rim along their joined
// edge.
fn land_trap(px: vec2<i32>, p: vec2<f32>, w: vec3<f32>) -> vec4<f32> {
    let colour = land_colour(6u);
    let counts = land_colour(7u);
    let circles = min(counts & 0xFFFFu, 64u);
    let n = circles + min(counts >> 16u, 32u);
    if (n == 0u || (colour >> 24u) == 0u) {
        return vec4<f32>(0.0);
    }
    var inside = -1.0;
    for (var i = 0u; i < n; i++) {
        inside = max(inside, trap_inside(i, circles, w.xy, w.z));
    }
    if (inside < 0.0) {
        return vec4<f32>(0.0);
    }
    // Only what faces up: the floor the trap lies on, not the walls round it.
    let sx = surface_step(px, p, w, vec2<i32>(1, 0));
    let sy = surface_step(px, p, w, vec2<i32>(0, 1));
    let facing = cross(sx, sy);
    if (abs(facing.z) < TRAP_FLOOR * length(facing)) {
        return vec4<f32>(0.0);
    }
    var shown = unpack4x8unorm(colour);
    // The rim: the passability's own band inside the edge, solid or dotted, along the stretches
    // of each zone's edge no other zone covers.
    let rim = bitcast<f32>(land_colour(4u));
    let px_m = clamp(max(length(sx.xy), length(sy.xy)), 0.001, 2.0);
    let width = max(LAND_RIM, px_m);
    if (rim <= 0.0 || inside >= width + px_m) {
        return shown;
    }
    var near = 1e9;
    var edge = vec4<f32>(0.0);
    for (var i = 0u; i < n; i++) {
        let k = trap_inside(i, circles, w.xy, w.z);
        if (k < 0.0 || k >= near) {
            continue;
        }
        let e = trap_edge(i, circles, w.xy);
        var covered = false;
        for (var j = 0u; j < n; j++) {
            if (j != i && trap_inside(j, circles, e.xy, w.z) > -TRAP_TOUCH) {
                covered = true;
                break;
            }
        }
        if (!covered) {
            near = k;
            edge = e;
        }
    }
    var band = 1.0 - smoothstep(width, width + px_m, near);
    let dots = bitcast<f32>(land_colour(5u));
    if (dots > 0.0 && near < 1e9) {
        // Round a circle, a whole number of dots, so none is cut where it closes.
        var gap = dots;
        if (edge.w > 0.0) {
            gap = edge.w / max(round(edge.w / dots), 1.0);
        }
        let r = 0.5 * width;
        let s = (fract(edge.z / gap) - 0.5) * gap;
        band = 1.0 - smoothstep(r, r + px_m, length(vec2<f32>(s, near - r)));
    }
    shown.a = mix(shown.a, max(shown.a, rim), band);
    return shown;
}

// The land's colour over pixel `px` and how much of it shows (alpha); none off the land. A trap
// zone is drawn over the grid: it marks a small hidden danger the ground's shape doesn't show.
fn land_shade(px: vec2<i32>, p: vec2<f32>) -> vec4<f32> {
    let size = frame.passing.z;
    if (size <= 0.0 && land_colour(7u) == 0u) {
        return vec4<f32>(0.0);
    }
    let bits = u32(textureLoad(t_surface, px, 0).a * 255.0 + 0.5);
    if ((bits & G_MOVES) != 0u) {
        return vec4<f32>(0.0);
    }
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0) {
        return vec4<f32>(0.0);
    }
    let w = world_at(p, d);
    let trap = land_trap(px, p, w);
    if (trap.a > 0.0) {
        return trap;
    }
    if (size <= 0.0 || (bits & (G_TERRAIN | G_WATER)) == 0u) {
        return vec4<f32>(0.0);
    }
    let q = (w.xy - frame.passing.xy) / size;
    let side = i32(frame.passing.w);
    let cell = vec2<i32>(floor(q));
    if (any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(side))) {
        return vec4<f32>(0.0);
    }
    let i = u32(cell.x * side + cell.y);
    let word = frame.passing_cells[i / 4u][i % 4u];
    let f = q - vec2<f32>(cell);
    let cut = (word & 1u) != 0u;
    var t = 0u;
    if ((cut && f.x < f.y) || (!cut && f.x + f.y > 1.0)) {
        t = 1u;
    }
    let kind = (word >> (1u + 3u * t)) & 7u;
    if (kind == 0u) {
        return vec4<f32>(0.0);
    }
    var shown = unpack4x8unorm(land_colour(kind - 1u));
    // The rim: a band inside ground a body can't cross along each edge it shares with ground it
    // can, a pixel or two wide far off, in its own colour made more opaque.
    let walls = (word >> (7u + 3u * t)) & 7u;
    let rim = bitcast<f32>(land_colour(4u));
    if (walls != 0u && kind >= LAND_STEEP && rim > 0.0 && shown.a > 0.0) {
        let sx = surface_step(px, p, w, vec2<i32>(1, 0));
        let sy = surface_step(px, p, w, vec2<i32>(0, 1));
        let px_m = clamp(max(length(sx.xy), length(sy.xy)), 0.001, 2.0);
        let width = max(LAND_RIM, px_m);
        let base = select(6u, 0u, cut) + 3u * t;
        let at = f * size;
        var near = 1e9;
        var along = 0.0;
        for (var e = 0u; e < 3u; e++) {
            if ((walls & (1u << e)) == 0u) {
                continue;
            }
            let a = LAND_CORNERS[base + e] * size;
            let b = LAND_CORNERS[base + (e + 1u) % 3u] * size;
            let ab = b - a;
            let u = clamp(dot(at - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
            let d = length(at - (a + ab * u));
            if (d < near) {
                near = d;
                along = u * length(ab);
            }
        }
        var band = 1.0 - smoothstep(width, width + px_m, near);
        // A dotted rim: round dots down the band's middle, `dots` metres apart along the edge.
        let dots = bitcast<f32>(land_colour(5u));
        if (dots > 0.0) {
            let r = 0.5 * width;
            let s = (fract(along / dots) - 0.5) * dots;
            band = 1.0 - smoothstep(r, r + px_m, length(vec2<f32>(s, near - r)));
        }
        shown.a = mix(shown.a, max(shown.a, rim), band);
    }
    return shown;
}

// The teleport aim's mark: a portal-blue ring in a dark edge on the ground, and a pillar of light
// rising from its middle, laid over the picture as the screen shows it, so it reads by day and
// night. Linear: the output shows the blue as sRGB (90, 170, 255).
const TELE_FILL: vec3<f32> = vec3<f32>(0.102, 0.402, 1.0);
const TELE_EDGE: vec3<f32> = vec3<f32>(0.01, 0.02, 0.05);
const TELE_BEAM: vec3<f32> = vec3<f32>(0.55, 0.8, 1.0);

// How much of the teleport mark's ring pixel `px` takes: x its fill, y its dark edge.
fn tele_ring(px: vec2<i32>, p: vec2<f32>) -> vec2<f32> {
    let c = frame.tele;
    if (c.w <= 0.0) {
        return vec2<f32>(0.0);
    }
    let d = textureLoad(t_depth, px, 0);
    if (d <= 0.0 || moves(px)) {
        return vec2<f32>(0.0);
    }
    let w = world_at(p, d);
    let sx = surface_step(px, p, w, vec2<i32>(1, 0));
    let sy = surface_step(px, p, w, vec2<i32>(0, 1));
    let level = ground_share(w, c.xyz, 0.4, sx, sy);
    if (level <= 0.0) {
        return vec2<f32>(0.0);
    }
    let across = max(length(sx), length(sy));
    let px_size = clamp(across / c.w, 0.002, 0.2);
    let r = length(w.xy - c.xy) / c.w;
    let band = abs(r - 1.0) - 0.09;
    let edge_w = max(2.0 * px_size, 0.05);
    let fill = 1.0 - smoothstep(-px_size, px_size, band);
    let edge = 1.0 - smoothstep(edge_w - px_size, edge_w + px_size, band);
    // A faint wash inside, so a small ring far off still shows where it lands.
    let wash = (1.0 - smoothstep(0.85, 1.0, r)) * 0.18;
    return vec2<f32>(max(fill, wash), edge) * level;
}

// How much of the teleport mark's pillar pixel `p` takes: brightest at its foot and its core,
// fading up its height, and hidden where something drawn stands in front of it.
fn tele_pillar(px: vec2<i32>, p: vec2<f32>) -> f32 {
    let c = frame.tele;
    let b = frame.tele_beam;
    if (c.w <= 0.0 || b.x <= 0.0) {
        return 0.0;
    }
    let eye = frame.camera.xyz;
    let v = normalize(world_at(p, 0.5) - eye);
    let flat = dot(v.xy, v.xy);
    if (flat < 1e-8) {
        return 0.0;
    }
    // The ray's closest pass to the pillar's upright line, along the ray and across.
    let t = dot(c.xy - eye.xy, v.xy) / flat;
    if (t <= 0.0) {
        return 0.0;
    }
    let near = eye + v * t;
    let across = length(near.xy - c.xy);
    let up = (near.z - c.z) / b.y;
    if (across >= b.x || up < 0.0 || up > 1.0) {
        return 0.0;
    }
    let d = textureLoad(t_depth, px, 0);
    if (d > 0.0 && dot(world_at(p, d) - eye, v) < t - b.x) {
        return 0.0;
    }
    let core = 1.0 - smoothstep(0.0, b.x, across);
    return core * core * pow(1.0 - up, 1.6);
}

// The waypoint's beacon (waypoint_beacon.rs): soft gold light standing there, its core as the screen
// shows it and the gold of its glow and of its light on the ground (linear), how far that reaches,
// metres, and how strong its core and glow are.
const BEACON_CORE: vec3<f32> = vec3<f32>(1.0, 0.86, 0.5);
const BEACON_GOLD: vec3<f32> = vec3<f32>(1.0, 0.48, 0.1);
const BEACON_POOL: f32 = 4.0;
const BEACON_GAIN: vec2<f32> = vec2<f32>(0.8, 0.6);

// `m` with the waypoint's beacon over it: hidden where something drawn stands before it, fading up
// its height into the sky, its light climbing slowly, and a soft light on the ground at its foot.
fn waypoint_beacon(m: vec3<f32>, px: vec2<i32>, p: vec2<f32>, dark: f32) -> vec3<f32> {
    let c = frame.beacon;
    if (c.w <= 0.0) {
        return m;
    }
    let look = frame.beacon_look;
    let eye = frame.camera.xyz;
    let v = normalize(world_at(p, 1e-4) - eye);
    // The ray's closest pass to the pillar's upright line, along the ray and across.
    let to = c.xy - eye.xy;
    let t = dot(to, v.xy) / max(dot(v.xy, v.xy), 1e-8);
    let near = eye + v * t;
    let across = length(near.xy - c.xy);
    if (t <= 0.0 || across >= max(c.w, BEACON_POOL)) {
        return m;
    }
    let d = textureLoad(t_depth, px, 0);
    var wall = 1e9;
    var out = m;
    if (d > 0.0) {
        let w = world_at(p, d);
        wall = dot(w - eye, v);
        let off = w - c.xyz;
        let pool = max(1.0 - dot(off.xy, off.xy) / (BEACON_POOL * BEACON_POOL), 0.0)
            * (1.0 - smoothstep(0.5, 2.5, abs(off.z)));
        out += (m + vec3<f32>(0.01)) * BEACON_GOLD * pool * pool * look.z * mix(0.5, 1.6, dark);
    }
    let a = across / c.w;
    let up = near.z - c.z;
    let h = up / look.x;
    if (a >= 1.0 || h >= 1.0) {
        return out;
    }
    let time = frame.sun_light.w;
    let tau = 6.2831853;
    // Thick air spreads its light: the core softens into the glow.
    let fog = fog_amount(t);
    let k = mix(5.0, 2.5, fog);
    let glow = (exp(-a * a * k) - exp(-k)) / (1.0 - exp(-k));
    var core = exp(-a * a * 24.0);
    // Slow swells of light climbing it.
    let climb = 1.0 + 0.16 * sin(tau * (h * 9.0 - fract(time / 12.0))) + 0.1 * sin(tau * (h * 23.0 - fract(time / 7.5)) + 1.3);
    if (look.w > 0.5) {
        // The spiral: two strands winding round each other, the nearer the brighter.
        let side = dot(near.xy - c.xy, normalize(vec2<f32>(-to.y, to.x))) / c.w;
        let turn = tau * (up / (c.w * 7.0) - fract(time / 16.0));
        let s = vec2<f32>(sin(turn), -sin(turn)) * 0.5;
        let z = vec2<f32>(cos(turn), -cos(turn)) * 0.35 + 0.65;
        let e = (vec2<f32>(side) - s) / 0.13;
        core = core * 0.25 + dot(exp(-e * e), z);
    }
    core = min(core, 1.0) * mix(1.0, 0.35, fog);
    let rest = max(1.0 - max(h, 0.0), 0.0);
    // Its foot runs a little under the land, which hides it, whatever the far land's shape.
    let share = look.y * climb * pow(rest, 1.6) * smoothstep(-0.3 - t * 0.02, 0.0, up)
        * smoothstep(t - c.w * 1.5, t, wall) * mix(1.0, 0.75, dark);
    if (share <= 0.0) {
        return out;
    }
    var shown = pow(max(out, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    let gold = pow(BEACON_GOLD, vec3<f32>(1.0 / 2.2));
    shown += gold * glow * share * BEACON_GAIN.y * (vec3<f32>(1.0) - min(shown, vec3<f32>(1.0)));
    shown = mix(shown, max(BEACON_CORE, shown * vec3<f32>(1.0, 0.95, 0.55)), min(core * share * BEACON_GAIN.x, 1.0));
    return pow(shown, vec3<f32>(2.2));
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    // The ACES filmic curve fitted with its input and output transforms (Hill).
    let m1 = mat3x3<f32>(
        vec3<f32>(0.59719, 0.07600, 0.02840),
        vec3<f32>(0.35458, 0.90834, 0.13383),
        vec3<f32>(0.04823, 0.01566, 0.83777),
    );
    let m2 = mat3x3<f32>(
        vec3<f32>(1.60475, -0.10208, -0.00327),
        vec3<f32>(-0.53108, 1.10813, -0.07276),
        vec3<f32>(-0.07367, -0.00605, 1.07602),
    );
    let v = m1 * x;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(m2 * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Khronos PBR Neutral's shoulder, without its toe: below the knee the picture is exactly what
// was lit, as the client's own frame is.
// How far the neutral curve's toe lowers the dark: PBR Neutral's 0.04 offset, eased in below 0.08.
const TOE: f32 = 0.04;

fn neutral(c_in: vec3<f32>) -> vec3<f32> {
    return neutral_to(c_in, 1.0, TOE);
}

// The neutral shoulder rolling off toward `top` instead of white: on a display with headroom
// (EDR), the highlights reach past SDR white, the picture below the knee unchanged.
fn neutral_to(c_in: vec3<f32>, top: f32, toe: f32) -> vec3<f32> {
    let start = 0.8 - 0.04;
    let desaturation = 0.15;
    var c = c_in;
    // The curve's toe (Khronos PBR Neutral's): the darkest few percent eased down, so shadows
    // read dark rather than a grey veil.
    // Only where the sky is seen: a sealed room's light lies wholly in the toe, which would
    // swallow its walls. Its share of the darkest channel is taken from the brightness, the hue
    // kept: taken from each channel, it deepened every dark colour (a faint purple to a strong one).
    if (frame.switches.x != 0u && toe > 0.0) {
        let x = min(c.r, min(c.g, c.b));
        let t = select(toe, x - x * x / (4.0 * toe), x < 2.0 * toe);
        let l = luma(c);
        c *= max(l - t, 0.0) / max(l, 1e-9);
    }
    let peak = max(c.r, max(c.g, c.b));
    if (peak < start) {
        return c;
    }
    let d = top - start;
    let new_peak = top - d * d / (peak + d - start);
    c *= new_peak / peak;
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(c, vec3<f32>(new_peak), g);
}

// How far past white (log2) a highlight's hue gives way to white: a lamp pool keeps its colour, the
// sun's disc burns white rather than a dull disc on a paler sky.
const WHITE_PAST: vec2<f32> = vec2<f32>(4.0, 8.0);

// A highlight's brightness eased on a log scale past one, its hue kept: a lamp pool at night stays
// the lamp's colour rather than the neutral curve's white.
fn shoulder(c: vec3<f32>) -> vec3<f32> {
    let peak = max(c.r, max(c.g, c.b));
    if (peak <= 1.0) {
        return c;
    }
    let white = smoothstep(WHITE_PAST.x, WHITE_PAST.y, log2(peak));
    return mix(c / peak, vec3<f32>(1.0), white) * (1.0 + log(peak));
}

fn agx_curve(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + 0.1191 * x - 0.00232;
}

// AgX (Sobotka's base look, render-hifi's fit), back to linear for the output's encoding.
fn agx(c: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
    );
    let outset = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
    );
    let lo = -12.47393;
    let hi = 4.026069;
    var v = inset * max(c, vec3<f32>(1e-10));
    v = clamp((log2(v) - lo) / (hi - lo), vec3<f32>(0.0), vec3<f32>(1.0));
    v = outset * agx_curve(v);
    return clamp(pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.2)), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_tonemap(in: FsIn) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    // The HDR target was drawn pre-exposed; the exposure in force replaces that.
    let e = exposure[0] / max(pre_exposure(), 1e-30);
    var c = textureLoad(hdr, px, 0).rgb;
    let b = textureSampleLevel(bloom, lin, in.pos.xy / frame.params.zw, 0.0).rgb;
    let dark = smoothstep(NIGHT_BLOOM.y, NIGHT_BLOOM.z, log2(max(exposure[0], 1e-30)));
    c += b * frame.params.y * mix(1.0, NIGHT_BLOOM.x, dark);
    if (has(F_PHYSICAL)) {
        // Night vision: under the dimmest light the eye's rods take over, and colour fades
        // toward a blue-grey (a moonlit field, not a purple one).
        let l = luma(c) / max(pre_exposure(), 1e-30);
        let rods = (1.0 - smoothstep(2.0e-5, 2.0e-3, l)) * 0.25;
        c = mix(c, vec3<f32>(luma(c)) * vec3<f32>(0.92, 0.96, 1.1), rods);
    }
    c *= e;
    // The ambience the eye stands in: its saturation and colour, eased off where the light is
    // bright, so a candle's glow keeps its warmth.
    let glowing = smoothstep(0.2, 0.8, luma(c));
    let graded = mix(vec3<f32>(luma(c)), c, frame.ambience_grade.w) * frame.ambience_grade.rgb;
    c = max(mix(graded, c, glowing), vec3<f32>(0.0));
    // The camera's w names the curve: 0 neutral, 1 ACES, 2 AgX.
    var m: vec3<f32>;
    if (frame.camera.w > 1.5) {
        m = agx(c);
    } else if (frame.camera.w > 0.5) {
        m = aces(c);
    } else {
        // The display's headroom over SDR white (`lists.w`, 1 with none): an EDR output lets
        // the highlights past white; the night's shoulder eases only what is past the headroom.
        let top = max(bitcast<f32>(frame.lists.w), 1.0);
        // A night lies wholly in the toe, which would swallow it: the toe eases off in the dark.
        m = clamp(neutral_to(shoulder(c / top) * top, top, TOE * (1.0 - dark)), vec3<f32>(0.0),
                  vec3<f32>(top));
    }
    // The waypoint's beacon, under every mark.
    m = waypoint_beacon(m, px, in.pos.xy, dark);
    // The land's passability, under the navigation marks, in the colours asked for as the
    // screen shows them.
    let land = land_shade(px, in.pos.xy);
    if (land.a > 0.0) {
        let shown = pow(max(m, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        m = pow(mix(shown, land.rgb, land.a), vec3<f32>(2.2));
    }
    // The range rings, under the navigation marks, in their gold as the screen shows it.
    let range = range_rings(px, in.pos.xy);
    if (range > 0.0) {
        let shown = pow(max(m, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        m = pow(mix(shown, RANGE_COLOUR, range * 0.9), vec3<f32>(2.2));
    }
    // The navigation marks, under the highlights, each in its own colour.
    let nav = nav_marks(px, in.pos.xy);
    if (nav.light.x > 0.0 || nav.light.y > 0.0) {
        // The palette is the colours as the screen shows them, so they keep their hue on grass.
        let shown = unpack4x8unorm(nav.colour).rgb;
        m = hl_over(m, nav.light, mix(shown, vec3<f32>(1.0), 0.2), shown);
    }
    // The highlights, over the picture.
    if (frame.select.y != 0u && frame.select.y != frame.select.x) {
        m = mix(lift(m, px, frame.select.y, HOVERED, 0.2), HOVERED, outline(px, frame.select.y) * 0.8);
    }
    if (frame.select.x != 0u) {
        var tint = SELECTED;
        if (frame.select.w != 0u) {
            tint = unpack4x8unorm(frame.select.w).rgb;
        }
        m = mix(lift(m, px, frame.select.x, tint, 0.3), tint, outline(px, frame.select.x));
        if (frame.select.z != 0u) {
            let shown = pow(tint, vec3<f32>(1.0 / 2.2));
            m = hl_over(m, ring(px, in.pos.xy), mix(shown, vec3<f32>(1.0), 0.3), shown);
        }
    }
    // The waypoint's ring round the player, over the picture as the screen shows it.
    let wp = waypoint_ring(px, in.pos.xy);
    if (wp.x > 0.0 || wp.y > 0.0) {
        m = hl_over(m, wp, HL_CORE, HL_GLOW);
    }
    // The teleport aim's ring and pillar, over the picture as the screen shows it.
    let tr = tele_ring(px, in.pos.xy);
    let tp = tele_pillar(px, in.pos.xy);
    if (tr.y > 0.0 || tp > 0.0) {
        var shown = pow(max(m, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        shown = mix(shown, pow(TELE_EDGE, vec3<f32>(1.0 / 2.2)), tr.y * 0.6);
        shown = mix(shown, pow(TELE_FILL, vec3<f32>(1.0 / 2.2)), tr.x * 0.85);
        shown = shown + pow(TELE_BEAM, vec3<f32>(1.0 / 2.2)) * tp * 0.7;
        m = pow(shown, vec3<f32>(2.2));
    }
    // About a quarter of an output level of dither, so the sky's gradients do not band.
    let n = fract(52.9829189 * fract(dot(in.pos.xy, vec2<f32>(0.06711056, 5.83715e-3)))) - 0.5;
    return vec4<f32>(max(m + n / 128.0 * sqrt(max(m, vec3<f32>(1e-4))), vec3<f32>(0.0)), 1.0);
}
