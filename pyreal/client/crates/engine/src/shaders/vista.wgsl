// A room seen through a pane (`VIEWS_VISTA`, vista.rs): what the eye's ray meets in a room standing
// deep behind a flat, upright opening, traced from the material table's rows and no mesh, and lit
// by its own lights. Places are metres in the pane's frame: x across it, y up, z in behind it.

struct VistaHit {
    t: f32,
    // In the frame of what it met: a solid's own, about its foot, or the room's.
    n: vec3<f32>,
    // Which solid it met, or none.
    solid: i32,
    // How far off the nearest thing within a pixel is.
    near: f32,
}

// What a pixel of the pane shows: its light, how far in it lies, and how far in the nearest thing
// within a pixel of it does, whose motion the pixel takes so edges stay smooth as the eye moves.
struct VistaSeen {
    c: vec3<f32>,
    t: f32,
    near: f32,
}

const VISTA_FAR: f32 = 1e9;

// `v` turned from the room's frame into that of a solid turned by the angle of sine and cosine `s`
// (its row's base_color.w holds the angle).
fn vista_turn(v: vec3<f32>, s: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(v.x * s.y + v.z * s.x, v.y, v.z * s.y - v.x * s.x);
}

// A solid's row: base_color the middle of its foot and its turn (radians); emissive half its
// breadth and depth in x and z, its height in y, its taper in w; roughness its tile, or -1 for
// crystal; metal its tint. `pixel` is a pixel's half breadth a metre off.
fn vista_solid(row: u32, k: i32, o: vec3<f32>, d: vec3<f32>, pixel: f32, was: VistaHit) -> VistaHit {
    let at = materials[row].base_color;
    let size = materials[row].emissive;
    var p = o - at.xyz;
    var w = d;
    // Most rays pass clear of the ball round it.
    let ball = p - vec3<f32>(0.0, size.y * 0.5, 0.0);
    let along = -dot(ball, d);
    let round = dot(size.xz, size.xz) + size.y * size.y * 0.25;
    let edge = pixel * max(along, 0.0);
    if (dot(ball, ball) - along * along > round * 1.05 + 2.1 * edge) {
        return was;
    }
    if (at.w != 0.0) {
        let s = vec2<f32>(sin(at.w), cos(at.w));
        p = vista_turn(p, s);
        w = vista_turn(w, s);
    }
    w = select(w, vec3<f32>(1e-6), abs(w) < vec3<f32>(1e-6));
    var near = 0.002;
    var far = was.t;
    var n = vec3<f32>(0.0);
    // The same for it a pixel broader.
    var near_wide = 0.002;
    var far_wide = was.near;
    // Its foot and its top.
    let up = vec2<f32>(-p.y, size.y - p.y) / w.y;
    if (min(up.x, up.y) > near) {
        near = min(up.x, up.y);
        n = vec3<f32>(0.0, -sign(w.y), 0.0);
    }
    far = min(far, max(up.x, up.y));
    let rise = edge / abs(w.y);
    near_wide = max(near_wide, min(up.x, up.y) - rise);
    far_wide = min(far_wide, max(up.x, up.y) + rise);
    // Its sides, each leaning in by its taper.
    let lean = size.xz * (1.0 - size.w) / size.y;
    for (var i = 0; i < 4; i++) {
        let g = select(-1.0, 1.0, (i & 1) == 1);
        let f = select(vec3<f32>(g, lean.x, 0.0), vec3<f32>(0.0, lean.y, g), i > 1);
        let raw = dot(f, w);
        let den = select(raw, 1e-6, abs(raw) < 1e-6);
        let t = (select(size.x, size.z, i > 1) - dot(f, p)) / den;
        let wide = t + edge / den;
        if (den < 0.0) {
            near_wide = max(near_wide, wide);
            if (t > near) {
                near = t;
                n = f;
            }
        } else {
            far = min(far, t);
            far_wide = min(far_wide, wide);
        }
    }
    let seen = select(was.near, near_wide, near_wide < far_wide && near_wide > 0.002);
    if (near >= far || dot(n, n) == 0.0) {
        return VistaHit(was.t, was.n, was.solid, seen);
    }
    return VistaHit(near, normalize(n), k, min(seen, near));
}

// Whether a solid that is not crystal stands within `far` metres of `o` toward `d`.
fn vista_shaded(first: u32, count: i32, o: vec3<f32>, d: vec3<f32>, far: f32) -> bool {
    for (var k = 0; k < count; k++) {
        let row = first + u32(k);
        if (materials[row].roughness >= 0.0
            && vista_solid(row, k, o, d, 0.0, VistaHit(far, vec3<f32>(0.0), -1, far)).solid >= 0) {
            return true;
        }
    }
    return false;
}

// How much of a light at `l` the dusty air shows along `t` metres of the ray.
fn vista_air(o: vec3<f32>, d: vec3<f32>, t: f32, l: vec3<f32>) -> f32 {
    let q = o - l;
    let b = dot(d, q);
    let h = sqrt(max(dot(q, q) - b * b, 0.0) + 0.02);
    return (atan((t + b) / h) - atan(b / h)) / h;
}

// A tint packed eight bits a part (`vista.rs` `packed`), 0 to 2.
fn vista_tint(w: f32) -> vec3<f32> {
    let u = u32(w);
    return vec3<f32>(f32(u & 255u), f32((u >> 8u) & 255u), f32(u >> 16u)) / 127.5;
}

fn vista(m: Material, uv: vec2<f32>, d: vec3<f32>, dx: vec2<f32>, dy: vec2<f32>, ddx: vec3<f32>,
         ddy: vec3<f32>) -> VistaSeen {
    // The rows: the pane and the room, its covers and air, then its tiles, solids and lights.
    let head = u32(m.emissive.y);
    let room = materials[head];
    let look = materials[head + 1u];
    let counts = u32(room.alpha_cutoff);
    let tiles = head + 2u;
    let solids = tiles + (counts & 31u);
    let count = i32((counts >> 5u) & 31u);
    let lights = solids + u32(count);
    let lit = i32(counts >> 10u);
    let half = room.emissive.x;
    let floor_y = room.emissive.y;
    let top = room.emissive.z;
    let eaves = room.emissive.w;
    let ridge = room.roughness;
    let deep = room.metal;

    let pane = room.base_color;
    let o = vec3<f32>(pane.x + uv.x * pane.z, pane.y + (1.0 - uv.y) * pane.w, 0.0);
    let ox = vec3<f32>(dx.x * pane.z, -dx.y * pane.w, 0.0);
    let oy = vec3<f32>(dy.x * pane.z, -dy.y * pane.w, 0.0);

    // The room is hollow, so the ray leaves it by the nearest of its planes.
    var h = VistaHit(VISTA_FAR, vec3<f32>(0.0, 0.0, -1.0), -1, VISTA_FAR);
    let slope = normalize(vec2<f32>(max(top - eaves, 1e-4), max(half - ridge, 1e-4)));
    let g = select(-1.0, 1.0, d.x > 0.0);
    var planes = array<vec4<f32>, 4>(
        vec4<f32>(g, 0.0, 0.0, half),
        vec4<f32>(0.0, select(-1.0, 1.0, d.y > 0.0), 0.0, select(-floor_y, top, d.y > 0.0)),
        vec4<f32>(0.0, 0.0, 1.0, deep),
        vec4<f32>(g * slope.x, slope.y, 0.0, slope.x * half + slope.y * eaves));
    for (var k = 0; k < 4; k++) {
        let q = planes[k];
        let den = dot(q.xyz, d);
        let t = (q.w - dot(q.xyz, o)) / max(den, 1e-6);
        if (den > 1e-6 && t < h.t) {
            h = VistaHit(max(t, 0.0), -q.xyz, -1, max(t, 0.0));
        }
    }
    let pixel = length(max(abs(ddx), abs(ddy)));
    for (var k = 0; k < count; k++) {
        h = vista_solid(solids + u32(k), k, o, d, pixel, h);
    }

    // Where it meets, in the frame its picture is laid in.
    let p = o + d * h.t;
    var q = p;
    var w = d;
    var ax = ox + ddx * h.t;
    var ay = oy + ddy * h.t;
    var s = vec2<f32>(0.0, 1.0);
    var tile = look.base_color.w;
    var tint = look.emissive.x;
    if (h.solid >= 0) {
        let solid = materials[solids + u32(h.solid)];
        s = vec2<f32>(sin(solid.base_color.w), cos(solid.base_color.w));
        q = vista_turn(p - solid.base_color.xyz, s);
        w = vista_turn(d, s);
        ax = vista_turn(ax, s);
        ay = vista_turn(ay, s);
        tile = solid.roughness;
        tint = solid.metal;
        // Laid from its own left foot.
        q += vec3<f32>(solid.emissive.x, 0.0, solid.emissive.z);
    } else if (h.n.y > 0.9) {
        tile = look.emissive.y;
        tint = look.emissive.z;
    }
    let back = vec2<f32>(-s.x, s.y);
    let face = min(dot(w, h.n), -1e-4);
    var n = vista_turn(h.n, back);
    var c = vista_tint(tint);
    var light = look.base_color.rgb;
    let crystal = tile < 0.0;
    if (crystal) {
        // Clouded and splintered inside, bright along its edges and where the eye grazes it.
        let solid = materials[solids + u32(h.solid)];
        let e = q - vec3<f32>(solid.emissive.x, 0.0, solid.emissive.z);
        let wide = solid.emissive.xz * mix(1.0, solid.emissive.w, e.y / solid.emissive.y);
        let rim = min(wide.x - abs(e.x), wide.y - abs(e.z)) + max(wide.x - abs(e.x), wide.y - abs(e.z));
        let grain = appear_noise(vec3<f32>(e.x * 9.0, e.y * 3.2, e.z * 9.0)) * 0.6
            + appear_noise(vec3<f32>(e.x * 23.0, e.y * 11.0, e.z * 23.0)) * 0.4;
        let pale = dot(c, vec3<f32>(0.33)) * vec3<f32>(1.0, 0.9, 0.75);
        c *= 0.16 + 1.9 * grain * grain + 0.6 * exp(-rim * rim * 9000.0) + 0.5 * pow(1.0 + face, 3.0);
        c += pale * 0.25 * max(dot(n, vec3<f32>(-0.39, 0.78, -0.49)), 0.0);
    } else {
        // Its tile, along the face and up it, mirrored at each repeat.
        var u = vec3<f32>(1.0, 0.0, 0.0);
        if (abs(h.n.x) > abs(h.n.z)) {
            u = vec3<f32>(0.0, 0.0, 1.0);
        }
        var v = vec3<f32>(0.0, 0.0, 1.0);
        if (abs(h.n.y) < 0.9) {
            v = normalize(vec3<f32>(0.0, 1.0, 0.0) - h.n * h.n.y);
        }
        let part = materials[tiles + u32(tile)].base_color;
        let size = materials[tiles + u32(tile)].emissive.xy;
        let r = fract(vec2<f32>(dot(q, u), dot(q, v)) / size * 0.5);
        let f = 1.0 - abs(1.0 - 2.0 * r);
        let turned = select(vec2<f32>(1.0), vec2<f32>(-1.0), r > vec2<f32>(0.5));
        // A little inside its part, so the parts beside it do not bleed in.
        let at = part.xy + part.zw * (0.004 + 0.992 * vec2<f32>(f.x, 1.0 - f.y));
        // The pixel's span where the ray meets it.
        let px = ax - w * dot(ax, h.n) / face;
        let py = ay - w * dot(ay, h.n) / face;
        let k = part.zw / size * mip_scale();
        let gx = vec2<f32>(dot(px, u), dot(px, v)) * k;
        let gy = vec2<f32>(dot(py, u), dot(py, v)) * k;
        if (m.tex_rough_metal != NO_TEXTURE) {
            c *= textureSampleGrad(textures[m.tex_rough_metal], samp_clamp, at, gx, gy).rgb;
        }
        if (m.tex_normal != NO_TEXTURE) {
            let b = unpack_normal(textureSampleGrad(textures[m.tex_normal], samp_clamp, at, gx, gy).rg);
            n = vista_turn(normalize(u * b.x * turned.x + v * b.y * turned.y + h.n * b.z), back);
        }
    }
    let lift = p + vista_turn(h.n, back) * 0.004;
    var air = vec3<f32>(0.0);
    for (var k = 0; k < lit; k++) {
        // base_color where it stands and its softening; emissive its colour and its beat;
        // roughness its air; metal 1 for shadows, 2 for a shaft, 3 for both.
        let l = materials[lights + u32(k)];
        let colour = l.emissive.rgb * (1.0 + l.emissive.w * sin(frame.shore.z * 1.3));
        air += colour * l.roughness * vista_air(o, d, h.t, l.base_color.xyz);
        if (crystal) {
            continue;
        }
        let to = l.base_color.xyz - lift;
        let far = length(to);
        let way = to / max(far, 1e-3);
        var got = max(dot(n, way), 0.0) / (l.base_color.w + far * far);
        if (l.metal > 1.5) {
            got *= smoothstep(0.45, 0.92, way.y);
        }
        if (got > 1e-4 && l.metal != 0.0 && l.metal != 2.0
            && vista_shaded(solids, count, lift, way, far - 0.05)) {
            got = 0.0;
        }
        light += colour * got;
    }
    if (!crystal) {
        // Darker where the walls and the floor meet.
        let corner = min(half - abs(p.x), min(deep - p.z, p.y - floor_y + 0.05));
        c *= light * (0.55 + 0.45 * smoothstep(0.0, 0.5, corner + select(0.12, 0.35, h.solid >= 0 || h.n.y > 0.9)));
    }
    return VistaSeen((c * exp(-0.05 * h.t) + air) * look.emissive.w, h.t, h.near);
}
