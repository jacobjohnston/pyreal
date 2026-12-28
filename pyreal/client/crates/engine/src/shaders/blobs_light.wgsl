// Liquid the light way (`blobs_light.rs`): `blobs.wgsl`'s liquid without
// its march. A ball's card finds the few balls of its body that shape its face once, in its
// corners; a pixel then finds the merged face of those few alone in a fixed handful of steps from
// where its view meets the ball and one more drawn out along their line, with the face's slope
// in closed form. A pixel is drawn by the
// cards of the balls its view enters first, and the depth test keeps the nearest of them. Lit as
// `blobs.wgsl` lights it (`blob_lit`).

// The neighbours a ball's face is merged with (a varying each: four leave the rims of nested
// balls showing close up, twelve add little), and the steps a pixel takes to its face.
const BLOB_LIGHT_NEAR: u32 = 8u;
const BLOB_LIGHT_STEPS: i32 = 4;
// How near the face the last step must come, metres: past it the view misses.
const BLOB_LIGHT_MISS: f32 = 0.003;
// How much later than a neighbour the view may enter a ball that still draws, of their merging.
const BLOB_LIGHT_SHARED: f32 = 1.0;

struct BlobLightOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // The ball's kind (x) and cell (y).
    @location(1) @interpolate(flat) what: vec2<u32>,
    // The ball, then its neighbours (a radius of 0 for none): centre and radius.
    @location(2) @interpolate(flat) own: vec4<f32>,
    @location(3) @interpolate(flat) near0: vec4<f32>,
    @location(4) @interpolate(flat) near1: vec4<f32>,
    @location(5) @interpolate(flat) near2: vec4<f32>,
    @location(6) @interpolate(flat) near3: vec4<f32>,
    @location(7) @interpolate(flat) near4: vec4<f32>,
    @location(8) @interpolate(flat) near5: vec4<f32>,
    @location(9) @interpolate(flat) near6: vec4<f32>,
    @location(10) @interpolate(flat) near7: vec4<f32>,
}

// How much of ball `a`'s face ball `b` shapes, `merge` apart at most: the radius of the ring they
// meet in, 0 where they do not meet; below 0 where `b` hides `a` whole.
fn blob_light_share(a: vec4<f32>, b: vec4<f32>, merge: f32) -> f32 {
    let d = distance(a.xyz, b.xyz);
    if (d + a.w + merge <= b.w) {
        return -1.0;
    }
    let ra = a.w + merge * 0.5;
    let rb = b.w + merge * 0.5;
    if (d >= ra + rb || d + rb <= ra) {
        return 0.0;
    }
    // `a` inside `b`, but for less than they merge over: all of its face.
    if (d + ra <= rb) {
        return ra;
    }
    let along = (d * d + ra * ra - rb * rb) / (2.0 * max(d, 1e-4));
    return sqrt(max(ra * ra - along * along, 0.0));
}

@vertex
fn vs_blob_light(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> BlobLightOut {
    let p = particles[i];
    let first = p.material & 0x7FFFu;
    let count = (p.material >> 15u) & 0xFFu;
    let kind = (p.material >> 23u) & 3u;
    let merge = blob_merge(kind);
    let b = blob_ball(i);
    // The balls that shape the most of its face, the most first.
    var near: array<vec4<f32>, BLOB_LIGHT_NEAR>;
    var share: array<f32, BLOB_LIGHT_NEAR>;
    var hidden = b.w <= 0.0;
    for (var k = 0u; k < count; k++) {
        let j = first + k;
        let c = blob_ball(j);
        if (j == i || c.w <= 0.0) {
            continue;
        }
        var s = blob_light_share(b, c, merge);
        if (s < 0.0) {
            hidden = true;
            break;
        }
        // Each in the slot of the least it beats.
        var held = c;
        for (var q = 0u; q < BLOB_LIGHT_NEAR; q++) {
            if (s > share[q]) {
                let was = near[q];
                let had = share[q];
                near[q] = held;
                share[q] = s;
                held = was;
                s = had;
            }
        }
    }
    let reach = b.w + merge;
    let to = b.xyz - frame.camera.xyz;
    let d = max(length(to), 1e-3);
    let fwd = to / d;
    let right = normalize(cross(fwd, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 0.0, 0.0));
    let up = cross(right, fwd);
    // On the ball's near side, wide enough to cover its outline in perspective (as `vs_blob`).
    let front = max(d - reach, 0.05);
    let half = reach * d / sqrt(max(d * d - reach * reach, 1e-4)) * front / d * 1.05;
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let q = corners[vi];
    let world = frame.camera.xyz + fwd * front + (right * q.x + up * q.y) * half;
    var out: BlobLightOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.what = vec2<u32>(kind, p.cell);
    out.own = b;
    out.near0 = near[0];
    out.near1 = near[1];
    out.near2 = near[2];
    out.near3 = near[3];
    // An acid spell's balls barely merge: the first four are enough (a radius of 0 for none).
    let few = kind == 2u;
    out.near4 = select(near[4], vec4<f32>(0.0), few);
    out.near5 = select(near[5], vec4<f32>(0.0), few);
    out.near6 = select(near[6], vec4<f32>(0.0), few);
    out.near7 = select(near[7], vec4<f32>(0.0), few);
    if (hidden || d <= reach) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

// The merged field of two balls so far (`f`, its slope `g`, its nearest ball's radius and how far
// from it in `r`) and ball `c`, at `x`.
struct BlobLightField {
    f: f32,
    g: vec3<f32>,
    r: vec2<f32>,
}

fn blob_light_join(so: BlobLightField, c: vec4<f32>, x: vec3<f32>, merge: f32) -> BlobLightField {
    // No ball: left as it was.
    if (c.w <= 0.0) {
        return so;
    }
    let to = x - c.xyz;
    let l = max(length(to), 1e-5);
    let f = l - c.w;
    // `blob_smin`, whose slope is its two slopes mixed alike.
    let h = clamp(0.5 + 0.5 * (f - so.f) / merge, 0.0, 1.0);
    var out: BlobLightField;
    out.f = mix(f, so.f, h) - merge * h * (1.0 - h);
    out.g = mix(to / l, so.g, h);
    out.r = select(so.r, vec2<f32>(c.w, f), f < so.r.y);
    return out;
}

fn blob_light_field(in: BlobLightOut, x: vec3<f32>, merge: f32) -> BlobLightField {
    let to = x - in.own.xyz;
    let l = max(length(to), 1e-5);
    var so: BlobLightField;
    so.f = l - in.own.w;
    so.g = to / l;
    so.r = vec2<f32>(in.own.w, so.f);
    so = blob_light_join(so, in.near0, x, merge);
    so = blob_light_join(so, in.near1, x, merge);
    so = blob_light_join(so, in.near2, x, merge);
    so = blob_light_join(so, in.near3, x, merge);
    so = blob_light_join(so, in.near4, x, merge);
    so = blob_light_join(so, in.near5, x, merge);
    so = blob_light_join(so, in.near6, x, merge);
    so = blob_light_join(so, in.near7, x, merge);
    return so;
}

// Where the view from `eye` along `dir` enters ball `c`; far where it misses it or there is none.
fn blob_light_enters(c: vec4<f32>, eye: vec3<f32>, dir: vec3<f32>) -> f32 {
    let oc = eye - c.xyz;
    let bq = dot(oc, dir);
    let disc = c.w * c.w - (dot(oc, oc) - bq * bq);
    return select(1e9, -bq - sqrt(max(disc, 0.0)), disc > 0.0 && c.w > 0.0);
}

@fragment
fn fs_blob_light(in: BlobLightOut) -> BlobLit {
    let kind = in.what.x;
    let merge = blob_merge(kind);
    let reach = in.own.w + merge;
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    // Where the view crosses the ball's reach.
    let oc = eye - in.own.xyz;
    let bq = dot(oc, dir);
    let disc = reach * reach - (dot(oc, oc) - bq * bq);
    if (disc <= 0.0) {
        discard;
    }
    let sq = sqrt(disc);
    let t_out = -bq + sq;
    var t = max(-bq - sq, 0.0);
    // Where the view enters a neighbour well before this ball, the face there is the neighbour's
    // card's to draw; balls entered within their merging of each other each draw, and the depth
    // test keeps the nearest, so their faces join without a seam.
    let enters = blob_light_enters(in.own, eye, dir);
    var first = blob_light_enters(in.near0, eye, dir);
    first = min(first, blob_light_enters(in.near1, eye, dir));
    first = min(first, blob_light_enters(in.near2, eye, dir));
    first = min(first, blob_light_enters(in.near3, eye, dir));
    first = min(first, blob_light_enters(in.near4, eye, dir));
    first = min(first, blob_light_enters(in.near5, eye, dir));
    first = min(first, blob_light_enters(in.near6, eye, dir));
    first = min(first, blob_light_enters(in.near7, eye, dir));
    if (first < enters - merge * BLOB_LIGHT_SHARED) {
        discard;
    }
    // From just before the ball where the view meets it: the merged face stands a little proud.
    if (enters < 1e8) {
        t = max(t, enters - merge * 0.5);
    }
    var x = eye + dir * t;
    var at = blob_light_field(in, x, merge);
    var was = at.f;
    for (var s = 0; s < BLOB_LIGHT_STEPS; s++) {
        was = at.f;
        t += at.f;
        x = eye + dir * t;
        at = blob_light_field(in, x, merge);
    }
    // The last step drawn out along the line of the last two: a view that grazes the face closes
    // on it slowly.
    if (at.f > 0.0 && was > at.f) {
        t += min(at.f * was / (was - at.f), at.f * 8.0) - at.f;
        x = eye + dir * t;
        at = blob_light_field(in, x, merge);
    }
    if (at.f > BLOB_LIGHT_MISS || t > t_out) {
        discard;
    }
    return blob_lit(kind, in.what.y, x, normalize(at.g), dir, t, at.r.x, in.clip.xy);
}
