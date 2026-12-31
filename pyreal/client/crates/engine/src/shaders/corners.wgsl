// Stone's rounded outside corners as a ray meets them, for the shadows. The includer binds the
// vertex pool as `corner_edges`.

// A corner's edge, laid after a mesh's own vertices (corners.rs): where it starts, the other face's
// normal (octahedral), its length, the most its radius may be, and its own face's normal.
struct CornerEdge {
    at: vec3<f32>,
    other: u32,
    len: f32,
    most: f32,
    face: u32,
    pad: u32,
}
// How the other face's picture lies from where an edge starts (corners.rs `Edge::laid`).
struct CornerPicture {
    uv: vec2<f32>,
    // Its change per metre along the edge, and into the face.
    along: vec2<f32>,
    into: vec2<f32>,
    // Its material's index and one, 0 for none; and the axes it is held along.
    material: u32,
    hold: u32,
}

// The other face's picture `e` along the edge at `at` in the pool (0 to 1), and none where no
// piece of it reaches.
fn corner_picture(at: u32, e: f32) -> CornerPicture {
    let pieces = corner_edges[at].pad;
    let first = at + (pieces & 0xFFFFFFu);
    let count = pieces >> 24u;
    if (count == 0u) {
        return CornerPicture();
    }
    var i = 0u;
    while (i + 1u < count && f32((corner_edges[first + i].pad >> 17u) & 0x1FFFu) < e * 8191.0) {
        i++;
    }
    let g = corner_edges[first + i];
    return CornerPicture(g.at.xy, vec2<f32>(g.at.z, g.len), vec2<f32>(g.most, bitcast<f32>(g.face)),
                         g.pad & 0x1FFFFu, g.pad >> 30u);
}

// A polygon with outside corners to round (corners.rs `MARK`).
const CORNERED: u32 = 2097152u;

// The edges a polygon rounds, from its vertex `index` with words `extra` and `extra2`: the first
// one's place in the pool, how many from bit 24.
fn corner_list(index: u32, extra: u32, extra2: u32) -> u32 {
    let list = (index + ((extra >> 7u) & 0x3FFFFFu)) | (((extra >> 2u) & 31u) << 24u);
    return select(0u, list, (extra2 & CORNERED) != 0u);
}

// How far along a ray the stone of a corner rounded to `r` lies: 0 where its start is not in the
// part rounded away, below 0 where it passes the corner by. `at`: how deep the start lies under each
// face; `way`: their change per metre; `c`: the cosine between the faces.
fn corner_ray(at: vec2<f32>, way: vec2<f32>, c: f32, r: f32) -> f32 {
    let u = at - r;
    let k = max(1.0 - c * c, 1e-3);
    let far = dot(u, u) - 2.0 * c * u.x * u.y - r * r * k;
    // Under both faces, past the arc's ends and outside its circle.
    if (min(at.x, at.y) < -1e-3 || u.x - c * u.y >= 0.0 || u.y - c * u.x >= 0.0 || far <= 0.0) {
        return 0.0;
    }
    let a = max(dot(way, way) - 2.0 * c * way.x * way.y, 1e-9);
    let b = dot(u, way) - c * (u.x * way.y + u.y * way.x);
    let within = b * b - a * far;
    if (within <= 0.0 || b >= 0.0) {
        return -1.0;
    }
    return (-b - sqrt(within)) / a;
}

// What a ray that meets a polygon at `p` finds of the stone there, its corners (`list`) rounded to
// `radius`: 0 the polygon itself, below 0 nothing, else the arc that far on. `p`, `radius` and `dir`
// (a metre of the ray) are in the mesh's own frame; the ray started `back` metres before `p`.
fn corner_met(list: u32, p: vec3<f32>, dir: vec3<f32>, back: f32, radius: f32) -> f32 {
    let first = list & 0xFFFFFFu;
    for (var i = 0u; i < (list >> 24u); i++) {
        let g = corner_edges[first + i];
        let own = oct_decode(unpack2x16snorm(g.face));
        let other = oct_decode(unpack2x16snorm(g.other));
        let rel = p - g.at;
        let r = min(radius, g.most);
        let under = -dot(rel, other);
        if (under > 2.0 * r) {
            continue;
        }
        let c = dot(own, other);
        let along = cross(own, other) / sqrt(max(1.0 - c * c, 1e-3));
        let e = dot(rel, along);
        if (e < 0.0 || e > g.len) {
            continue;
        }
        let into = -vec2<f32>(dot(dir, own), dot(dir, other));
        // A ray on its way out is followed back to where it came from.
        let way = select(-1.0, 1.0, into.x > 0.0);
        let met = corner_ray(vec2<f32>(0.0, under), into * way, c, r);
        if (met == 0.0) {
            continue;
        }
        if (way < 0.0) {
            if (met < 0.0 || met > back - 0.01) {
                return -1.0;
            }
            continue;
        }
        // Where it leaves by the other face or meets the arc must lie between the edge's ends.
        let on = select(met, -under / min(into.y, -1e-4), met < 0.0);
        let end = e + on * dot(dir, along);
        if (end >= 0.0 && end <= g.len) {
            return met;
        }
    }
    return 0.0;
}
