// The G-buffer: every instance the cull pass kept, drawn by bucket. The instance index is the
// draw's identity: it names the entry of the visible list, which names the instance and its
// material.

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) extra: u32,
    @location(4) extra2: u32,
}

struct VsOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) cur: vec4<f32>,
    @location(4) prev: vec4<f32>,
    @location(5) @interpolate(flat) material: u32,
    @location(6) @interpolate(flat) extra: u32,
    @location(7) @interpolate(flat) cell: u32,
//#if natural-edges
    // An impostor's: the eye's bearing round its upright axis, and its own x and y axes. `ax` holds
    // the rounded corners of a polygon that has them ([`corners_of`]).
//#else
    // An impostor's: the eye's bearing round its upright axis, and its own x and y axes.
//#end
    @location(8) @interpolate(flat) turn: f32,
    @location(9) @interpolate(flat) ax: vec3<f32>,
    @location(10) @interpolate(flat) ay: vec3<f32>,
    // The object it is part of, plus one (0: none), for picking and highlights.
    @location(11) @interpolate(flat) object: u32,
    // How far the object is faded out, 0 to 255; above it its level's crossfade code and, from
    // bit 16, a hash of the instance ([`screened`]).
    @location(12) @interpolate(flat) fade: u32,
    // The cover's vertex colour (its brightness); a model's baked shade inside what it wears.
    @location(13) shade: f32,
    // A player's head: how far from the border of its face picture, 0 at it to 1 a few millimetres
    // in (crate::face_detail::shape_head); 1 elsewhere, or below 0 by how far short of its own glow
    // a piece of a model that wakes is (appear.rs `show_word`). (Whether an instance moves is the top bit of
    // `fade`.)
    @location(14) border: f32,
    // Where on its model, in the model's own frame.
    @location(15) local: vec3<f32>,
}

// Whether pixel `p` of an object faded `fade & 255` (of 255) is left out this frame: a screen
// door that moves with the jitter, so the temporal resolve sees through it. Two levels crossfaded
// (the code in bits 8 to 15, its top bit the coarser level's) keep complementary pixels, the
// door shifted by the instance's hash so neighbours do not dissolve alike.
fn screened(p: vec2<f32>, fade: u32) -> bool {
    if (fade == 0u) {
        return false;
    }
    let n = door(p);
    if (n < f32(fade & 0xFFu) / 255.0) {
        return true;
    }
    let code = (fade >> 8u) & 0xFFu;
    if (code == 0u) {
        return false;
    }
    let m = fract(n + f32(fade >> 16u) / 65536.0);
    let t = f32(code & 0x7Fu) / 127.0;
    let coarse = (code & 0x80u) != 0u;
    return (coarse && m >= t) || (!coarse && m < t);
}

// The screen door's noise at pixel `p`: interleaved gradient noise raised an eighth more each
// phase of the jitter (its x, a base-2 Halton step), so a pixel's eight thresholds stand evenly
// apart and the temporal resolve averages them to the fade.
fn door(p: vec2<f32>) -> f32 {
    let phase = round((frame.jitter.x * frame.params.z * 0.5 + 0.5) * 8.0) / 8.0;
    return fract(fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715)))) + phase);
}

// An instance's sway word while it appears or vanishes (appear.rs `APPEAR`): this bit, and the
// share of it left out in the low byte.
const APPEAR: u32 = 0x8000u;
// Blotches of a dissolving object's noise, per metre of its own model.
const DISSOLVE_SCALE: f32 = 9.0;

// The share left out of an instance with sway word `sway`, 0 to 255.
fn appear_share(sway: u32) -> u32 {
    return select(0u, sway & 0xFFu, (sway & APPEAR) != 0u);
}

// How far a vertex at `local` of a model drawn out along its own height moves (`police_box.rs`
// `drawn_out`; `m` its rows): bent into a slack curve about HEART_HIGH and drawn to a point at its
// ends, by the share in the sway word's second byte.
const HEART_HIGH: f32 = 2.1;
const DRAWN_BENDS: vec4<f32> = vec4<f32>(0.62, 1.9, 0.34, 1.3);
fn drawn_out(sway: u32, local: vec3<f32>, m: array<vec4<f32>, 3>) -> vec3<f32> {
    if ((sway & APPEAR) == 0u) {
        return vec3<f32>(0.0);
    }
    let k = f32((sway >> 8u) & 127u) / 127.0;
    let ax = vec3<f32>(m[0].x, m[1].x, m[2].x);
    let ay = vec3<f32>(m[0].y, m[1].y, m[2].y);
    let z = local.z - HEART_HIGH;
    let point = k * min(z * z / (HEART_HIGH * HEART_HIGH), 1.0);
    let bend = normalize(ax) * (DRAWN_BENDS.x * sin(z * DRAWN_BENDS.y))
        + normalize(ay) * (DRAWN_BENDS.z * sin(z * DRAWN_BENDS.w));
    return bend * k - (ax * local.x + ay * local.y) * point;
}

fn appear_hash(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

// Smooth value noise over a model, 0 to 1.
fn appear_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(appear_hash(i), appear_hash(i + vec3<f32>(1.0, 0.0, 0.0)), u.x),
                mix(appear_hash(i + vec3<f32>(0.0, 1.0, 0.0)), appear_hash(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(appear_hash(i + vec3<f32>(0.0, 0.0, 1.0)), appear_hash(i + vec3<f32>(1.0, 0.0, 1.0)), u.x),
                mix(appear_hash(i + vec3<f32>(0.0, 1.0, 1.0)), appear_hash(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

// Whether pixel `p` at `local` on its model is left out of an object dissolving `share` (of 255):
// blotches over the model with a dithered fringe the temporal resolve softens. The noise is
// stretched from its middle so the share left out follows `share` near evenly.
fn dissolved(local: vec3<f32>, share: u32, p: vec2<f32>) -> bool {
    if (share == 0u) {
        return false;
    }
    let blotch = saturate((appear_noise(local * DISSOLVE_SCALE) - 0.5) * 2.6 + 0.5);
    let n = blotch * 0.8 + door(p) * 0.2;
    return n < f32(share) / 255.0;
}

// An object's fade word: its own fade and its level's crossfade code, with the instance's hash.
fn fade_word(own: u32, code: u32, instance: u32) -> u32 {
    if (code == 0u) {
        return own;
    }
    var h = instance * 0x9E3779B9u;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = h ^ (h >> 13u);
    return own | (code << 8u) | (h & 0x7FFF0000u);
}

struct GOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec2<f32>,
    @location(2) material: vec4<f32>,
    @location(3) motion: vec2<f32>,
    @location(4) id: u32,
    @location(5) object: u32,
}

// A transform's rows turned to the eye as degrade mode `mode` turns a part (the client's
// `calc_draw_frame`): 2 aims its y axis at the eye, 3 to 5 keep its x, y or z axis and turn the
// next one toward the eye. Each axis keeps its scale.
fn billboard(rows: array<vec4<f32>, 3>, mode: u32) -> array<vec4<f32>, 3> {
    if (mode < 2u || mode > 5u) {
        return rows;
    }
    var c = array<vec3<f32>, 3>(
        vec3<f32>(rows[0].x, rows[1].x, rows[2].x),
        vec3<f32>(rows[0].y, rows[1].y, rows[2].y),
        vec3<f32>(rows[0].z, rows[1].z, rows[2].z),
    );
    let s = vec3<f32>(length(c[0]), length(c[1]), length(c[2]));
    var a = array<vec3<f32>, 3>(c[0] / max(s.x, 1e-6), c[1] / max(s.y, 1e-6), c[2] / max(s.z, 1e-6));
    let origin = vec3<f32>(rows[0].w, rows[1].w, rows[2].w);
    var v = origin - frame.camera.xyz;
    if (length(v) <= 0.0002) {
        v = vec3<f32>(0.0, 0.0, 1.0);
    } else {
        v = normalize(v);
    }
    if (mode == 2u) {
        var x = cross(v, vec3<f32>(0.0, 0.0, 1.0));
        x = select(vec3<f32>(1.0, 0.0, 0.0), normalize(x), length(x) > 1e-4);
        a[0] = x;
        a[1] = v;
        a[2] = cross(x, v);
    } else {
        let nxt = array<u32, 3>(2u, 0u, 1u);
        let k = mode - 3u;
        let axis = a[k];
        var p = v - axis * dot(axis, v);
        if (length(p) < 1e-4) {
            p = a[nxt[k]];
        } else {
            p = normalize(p);
        }
        if (abs(dot(p, axis)) <= 0.001) {
            a[nxt[k]] = p;
            a[nxt[nxt[k]]] = cross(p, axis);
        }
    }
    c[0] = a[0] * s.x;
    c[1] = a[1] * s.y;
    c[2] = a[2] * s.z;
    return array<vec4<f32>, 3>(
        vec4<f32>(c[0].x, c[1].x, c[2].x, origin.x),
        vec4<f32>(c[0].y, c[1].y, c[2].y, origin.y),
        vec4<f32>(c[0].z, c[1].z, c[2].z, origin.z),
    );
}

// The eye's bearing round an upright model's axis, in its own frame (0 along its x, toward y).
fn bearing(rows: array<vec4<f32>, 3>) -> f32 {
    let to = frame.camera.xyz - vec3<f32>(rows[0].w, rows[1].w, rows[2].w);
    let ax = vec3<f32>(rows[0].x, rows[1].x, rows[2].x);
    let ay = vec3<f32>(rows[0].y, rows[1].y, rows[2].y);
    return atan2(dot(to, ay) / max(dot(ay, ay), 1e-8), dot(to, ax) / max(dot(ax, ax), 1e-8));
}

// The picture scroll of the material visible entry word `word` names, repeats a second
// (`VIEWS_SCROLL`); none unless the word is marked `DRAW_SCROLLS`.
fn scroll_of(word: u32) -> vec2<f32> {
    if ((word & DRAW_SCROLLS) == 0u) {
        return vec2<f32>(0.0);
    }
    let m = materials[word & 0xFFFFu];
    if ((m.views & VIEWS_SCROLL) == 0u || (m.flags & (M_IMPOSTOR | M_FACE | M_TINTED_ICE)) != 0u) {
        return vec2<f32>(0.0);
    }
    return m.emissive.yz;
}

// An impostor's quad corner (x across, z up) turned about the axis to face the eye at `turn`.
fn facing(local: vec3<f32>, turn: f32) -> vec3<f32> {
    return vec3<f32>(-sin(turn) * local.x, cos(turn) * local.x, local.z);
}

@vertex
//#if natural-edges
fn vs_main(v: VsIn, @builtin(instance_index) entry: u32, @builtin(vertex_index) index: u32) -> VsOut {
//#else
fn vs_main(v: VsIn, @builtin(instance_index) entry: u32) -> VsOut {
//#end
    let e = visible[entry];
    let inst = instances[e.x];
    // The material word carries the drawn level's billboard mode in its top byte and its
    // crossfade code below it.
    let mode = (e.y >> 24u) & 0x7Fu;
    let m = billboard(array<vec4<f32>, 3>(inst.m0, inst.m1, inst.m2), mode);
    let p = billboard(array<vec4<f32>, 3>(inst.p0, inst.p1, inst.p2), mode);
    var local = v.position;
    var turn = 0.0;
    let posed = (inst.sway & SKINNED) != 0u;
    if (mode == IMPOSTOR_MODE) {
        turn = bearing(m);
        local = facing(local, turn);
    } else if (!posed) {
        local = face_push(e.y & 0xFFFFu, local, oct_decode(v.normal), v.uv, v.extra);
    }
    var world = xform(m[0], m[1], m[2], local);
    var prev = xform(p[0], p[1], p[2], local);
    if (posed) {
        // A posed body's vertex carries where it stood last frame.
        let was = v.position + vec3<f32>(unpack2x16float(v.extra), unpack2x16float(v.extra2).x);
        prev = xform(p[0], p[1], p[2], was);
    }
    if (inst.sway != 0u && !posed && mode < 2u && (inst.sway & APPEAR) == 0u) {
        // The pack's growth sways in the wind.
        let s = unpack2x16float(inst.sway);
        let foot = vec3<f32>(m[0].w, m[1].w, m[2].w);
        let rise = v.position.z / max(s.y, 0.01);
        let tall = s.y * length(vec3<f32>(m[0].z, m[1].z, m[2].z));
        world += sway_at(foot, v.position, rise, tall, frame.sun_light.w) * s.x;
        prev += sway_at(foot, v.position, rise, tall, frame.wind.w) * s.x;
    }
    if (!posed && (inst.sway & APPEAR) != 0u) {
        let drawn = drawn_out(inst.sway, local, m);
        world += drawn;
        prev += drawn;
    }
    var out: VsOut;
    out.turn = turn;
    out.ax = normalize(vec3<f32>(inst.m0.x, inst.m1.x, inst.m2.x));
    out.ay = normalize(vec3<f32>(inst.m0.y, inst.m1.y, inst.m2.y));
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normalize(xform_dir(m[0], m[1], m[2], oct_decode(v.normal)));
    let scroll = scroll_of(e.y);
    out.uv = v.uv + fract(scroll * frame.shore.z);
    out.cur = out.clip;
    out.prev = frame.prev_view_proj * vec4<f32>(prev, 1.0);
    out.material = e.y & 0xFFFFu;
    // A posed body's word is where it stood; any other's, the ground's cell or a polygon's hold.
    out.extra = select(v.extra, 0u, posed);
    if (!posed) {
        out.extra |= ((v.extra2 >> WEAR_SHIFT) & 3u) << WEAR_HELD;
//#if natural-edges
    }
    if (!posed && (v.extra2 & CORNERED) != 0u) {
        let list = corner_list(index, v.extra, v.extra2);
        out.ax = vec3<f32>(f32(list & 0xFFFFFFu), f32(list >> 24u), 0.0);
        out.extra &= ~0x1FFFFFFCu;
//#end
    }
    // A scrolling picture repeats, never held to its edge.
    if (any(scroll != vec2<f32>(0.0))) {
        out.extra &= ~3u;
    }
    // The share left out while it appears or vanishes rides in the cell's top byte.
    out.cell = (inst.cell & 0xFFFFFFu) | (appear_share(inst.sway) << 24u);
    out.fade = fade_word(inst.cell >> 24u, (e.y >> 16u) & 0xFFu, e.x);
    out.object = inst.object + 1u;
    out.fade |= select(0u, 1u << 31u, e.x >= bitcast<u32>(frame.snow.w));
    out.border = 1.0;
    if (!posed && (materials[e.y & 0xFFFFu].flags & M_FACE) != 0u) {
        out.border = 1.0 - f32((v.extra >> 8u) & 255u) / 255.0;
    } else if ((inst.sway & (SKINNED | APPEAR)) == APPEAR) {
        out.border = -f32((inst.sway >> 16u) & 255u) / 255.0;
    }
    out.local = v.position;
    out.shade = select(f32(v.extra2 & 255u) / 255.0, 0.0, posed);
    // A ground's copy over its neighbour's border (`ground_blend`) carries its share there in
    // `shade` instead: 2 over it, 4 over where its noise runs the other way.
    if (!posed && (v.extra2 & BLEND_COPY) != 0u) {
        let flip = (v.extra2 & BLEND_FLIP) != 0u;
        out.shade = select(2.0, 4.0, flip) + f32((v.extra2 >> 8u) & 255u) / 255.0;
    }
    // An overlay's share of its surface (`overlay_kept`) rides in `shade` from 6.
    if (!posed && (v.extra2 & COVERAGE) != 0u) {
        out.shade = 6.0 + f32((v.extra2 >> 8u) & 255u) / 255.0;
    }
    return out;
}

// An overlay's vertex (pack.rs `COVERAGE`), its share of the surface in the byte above.
const COVERAGE: u32 = 262144u;
// Which of Wear Patterns' stains lies over a polygon (mesh.rs `WEAR_SHIFT`: 0 none, 1 a dungeon
// room's, 2 a building's rooms', 3 its outside's), carried on in `extra` from `WEAR_HELD`.
const WEAR_SHIFT: u32 = 19u;
const WEAR_HELD: u32 = 29u;
// The face of a building's outside that looks at least this far up is its roof's.
const WEAR_ROOF_UP: f32 = 0.5;

// How much a stain (`w`, a row of `frame.weathering`) darkens `p` (render space) on a face of
// normal `n`, 0 to 1: one stamp of its picture to each square of `w.z` metres along the face's
// nearest world plane, each placed, turned, sized and mirrored by a hash of its square, so a place
// always looks the same and no two rooms match. A stamp fades out toward its inscribed circle, so
// any picture, tiling or not, lies as a round patch. An upright stain (`WEATHER_UPRIGHT`) keeps its
// picture's top up on a wall, mirrored at most, for streaks and soot. Its two pictures (`w.x`, the
// second's slot from bit 16) hold up to eight stains, one a channel (`WEATHER_CHANNELS`); each stamp
// takes one by another hash. With `WEATHER_FOOT` the last two lie only at a wall's foot, fading
// out up to `WEAR_FOOT_TOP` metres above its model's floor (`foot`).
const WEATHER_UPRIGHT: u32 = 1u;
// Shown in red as deep as it would darken, for review (`WEATHER_SHOW`).
const WEATHER_SHOW: u32 = 2u;
const WEATHER_FOOT: u32 = 8u;
// The stains in its pictures' channels less one, three bits from here.
const WEATHER_CHANNELS: u32 = 4u;
const WEAR_FOOT_TOP: f32 = 2.5;
fn weathering(w: vec4<f32>, p: vec3<f32>, n: vec3<f32>, wdx: vec3<f32>, wdy: vec3<f32>, foot: f32) -> f32 {
    let size = w.z;
    let flags = bitcast<u32>(w.w);
    let upright = (flags & WEATHER_UPRIGHT) != 0u;
    let channels = f32(((flags >> WEATHER_CHANNELS) & 7u) + 1u);
    let slots = bitcast<u32>(w.x);
    // The foot's stains, none above it.
    let low = select(1.0, 1.0 - smoothstep(1.0, WEAR_FOOT_TOP, foot), (flags & WEATHER_FOOT) != 0u);
    let a = abs(n);
    var q = p.xy;
    var gx = wdx.xy;
    var gy = wdy.xy;
    // The plane, and which slab of it along its normal: facing walls and storeys differ.
    var shift = vec2<f32>(origin_block()) * (192.0 / size);
    let o = origin_cells(size);
    var plane = 2 + 8 * i32(floor(p.z / size));
    if (a.x >= a.y && a.x >= a.z) {
        q = p.yz; gx = wdx.yz; gy = wdy.yz; shift = vec2<f32>(shift.y, 0.0);
        plane = 8 * (i32(floor(p.x / size + o.z)) + i32(o.x));
    } else if (a.y >= a.z) {
        q = p.xz; gx = wdx.xz; gy = wdy.xz; shift = vec2<f32>(shift.x, 0.0);
        plane = 1 + 8 * (i32(floor(p.y / size + o.w)) + i32(o.y));
    }
    let whole = floor(shift);
    let t = q / size + (shift - whole) - 0.5;
    let base = floor(t);
    var clean = 1.0;
    for (var k = 0; k < 4; k++) {
        let c = base + vec2<f32>(f32(k & 1), f32(k >> 1u));
        let cell = vec2<i32>(c) + vec2<i32>(whole);
        let h0 = land_hash(cell + vec2<i32>(plane * 7919, 0));
        let h1 = land_hash(cell + vec2<i32>(31, plane * 104729 + 17));
        let h2 = land_hash(cell + vec2<i32>(-53, 211 + plane));
        let h3 = land_hash(cell + vec2<i32>(977, -401 - plane));
        // Its middle within 0.3 of its square's, its picture 0.9 to 1.3 squares across.
        let mid = c + 0.5 + (vec2<f32>(h0, h1) - 0.5) * 0.6;
        let span = 0.9 + 0.4 * h2;
        let ang = h3 * 6.2831853;
        let flip = select(1.0, -1.0, fract(h3 * 61.0) > 0.5);
        var rot = mat2x2<f32>(cos(ang) * flip, sin(ang), -sin(ang) * flip, cos(ang));
        // On a wall the second axis runs up, the picture's down.
        if (upright && a.z < 0.7) {
            rot = mat2x2<f32>(flip, 0.0, 0.0, -1.0);
        }
        let uv = rot * ((t + 0.5 - mid) / span) + 0.5;
        let r = length(uv - 0.5);
        if (r < 0.5) {
            let g = mip_scale() / (size * span);
            let k = u32(min(floor(fract(h2 * 7.31 + h0 * 3.17) * channels), channels - 1.0));
            let slot = select(slots & 0xFFFFu, slots >> 16u, k >= 4u);
            let t4 = textureSampleGrad(textures[slot], samp_repeat, uv, rot * gx * g, rot * gy * g);
            let c = k & 3u;
            var d = dot(t4, vec4<f32>(f32(c == 0u), f32(c == 1u), f32(c == 2u), f32(c == 3u)));
            if (k >= 6u) {
                d *= low;
            }
            clean *= 1.0 - d * smoothstep(0.5, 0.38, r);
        }
    }
    return 1.0 - clean;
}

// Whether an overlay covering `share` of its surface is kept at `uv`: where its height stands
// above the share left bare, its highest first, so its edge breaks up along its own picture; a
// dithered fringe the temporal resolve softens.
fn overlay_kept(m: Material, share: f32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, hold: u32,
           p: vec2<f32>) -> bool {
    if (share >= 1.0) {
        return true;
    }
    var h = 0.5;
    if ((m.flags & M_HAS_HEIGHT) != 0u) {
        h = pic_grad(m.tex_height, uv, dx, dy, hold).r;
    }
    return h * 0.85 + door(p) * 0.15 > 1.0 - share;
}

// `ground_blend`'s copy and the way its noise runs, in a vertex's second word.
const BLEND_COPY: u32 = 65536u;
const BLEND_FLIP: u32 = 131072u;
// How far the noise moves a ground's border from where the shares meet, a share of the way.
const BLEND_RAGGED: f32 = 0.45;

// Where `shade` turns from a baked shade (0 to 1) to a ground's copy (from 2), to a flipped copy
// (from 4) and to an overlay (from 6): mid-gap, since interpolating a corner's 6 across a triangle
// may land a hair under it, which drew a bare overlay's triangle whole.
const SHADE_COPY: f32 = 1.5;
const SHADE_FLIP: f32 = 3.5;
const SHADE_OVERLAY: f32 = 5.5;

// Whether a ground's copy over its neighbour's border is kept at `world` (its `shade` as
// `vs_main` gives it): where its share and a ragged noise outweigh the ground under it, so the
// border wanders as the land's does. Anything else is kept.
fn blend_kept(shade: f32, world: vec2<f32>) -> bool {
    if (shade < SHADE_COPY || shade >= SHADE_OVERLAY) {
        return true;
    }
    let flip = shade >= SHADE_FLIP;
    let share = shade - select(2.0, 4.0, flip);
    let n = land_noise(world, 0.9) * 0.65 + land_noise(world + vec2<f32>(7.3, 2.9), 0.3) * 0.35 - 0.5;
    return share + BLEND_RAGGED * select(n, -n, flip) > 0.5;
}

// A vertex's baked shade inside what it wears; none on a ground's copy.
fn inside_shade(shade: f32) -> f32 {
    return select(shade, 0.0, shade >= SHADE_COPY);
}

// The ground's depth prepass: the same vertices, no outputs, the rooms cut out.
struct DepthOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) extra: u32,
}

@vertex
fn vs_depth(v: VsIn, @builtin(instance_index) i: u32) -> DepthOut {
    let inst = instances[i];
    let world = xform(inst.m0, inst.m1, inst.m2, v.position);
    var out: DepthOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.extra = v.extra;
    return out;
}

fn motion(cur: vec4<f32>, prev: vec4<f32>) -> vec2<f32> {
    return motion_of(cur, prev);
}

// The sky's motion, drawn over the depth's clear value alone: the camera's turn, as for a point
// infinitely far off.
@vertex
fn vs_sky_motion(@builtin(vertex_index) i: u32) -> @builtin(position) @invariant vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

struct SkyMotion {
    @location(3) motion: vec2<f32>,
}

@fragment
fn fs_sky_motion(@builtin(position) pos: vec4<f32>) -> SkyMotion {
    let ndc = vec2<f32>(pos.x / frame.params.z * 2.0 - 1.0, 1.0 - pos.y / frame.params.w * 2.0);
    let d = vec4<f32>(view_line(ndc), 0.0);
    var o: SkyMotion;
    o.motion = motion_of(frame.view_proj * d, frame.prev_view_proj * d);
    return o;
}

fn pack(albedo: vec3<f32>, n: vec3<f32>, rough: f32, metal: f32, emissive: f32, bits: u32,
        material: u32, cur: vec4<f32>, prev: vec4<f32>) -> GOut {
    var g: GOut;
    g.albedo = vec4<f32>(albedo, 1.0);
    g.normal = oct_encode(n);
    g.material = vec4<f32>(rough, metal, emissive, f32(bits) / 255.0);
    g.motion = motion(cur, prev);
    g.id = material;
    g.object = 0u;
    return g;
}

// `n` bent by a tangent-space normal `t` (x along the picture's width, y up it), the tangent
// frame taken from the surface's screen derivatives, as no vertex carries one.
fn bend(n: vec3<f32>, t: vec3<f32>, wdx: vec3<f32>, wdy: vec3<f32>, dx: vec2<f32>,
        dy: vec2<f32>) -> vec3<f32> {
    let p2 = cross(wdy, n);
    let p1 = cross(n, wdx);
    let tu = p2 * dx.x + p1 * dy.x;
    let tv = p2 * dx.y + p1 * dy.y;
    let s = inverseSqrt(max(max(dot(tu, tu), dot(tv, tv)), 1e-20));
    // Up the picture is against its rows, so against v.
    return normalize(tu * s * t.x - tv * s * t.y + n * t.z);
}

// A two-channel normal's third part.
fn unpack_normal(rg: vec2<f32>) -> vec3<f32> {
    let xy = rg * 2.0 - 1.0;
    return vec3<f32>(xy, sqrt(max(1.0 - dot(xy, xy), 0.0)));
}

// Where in an impostor's atlas one of the two views either side of bearing `turn` keeps `uv`
// (the farther one where `pick`, 0 to 1, is under the bearing's share past the nearer), and the
// size of a tile in the atlas (for the derivatives).
fn impostor_uv(m: Material, uv: vec2<f32>, turn: f32, pick: f32) -> vec4<f32> {
    let count = max(m.views & 0xFFu, 1u);
    let cols = max((m.views >> 8u) & 0xFFu, 1u);
    let rows = (count + cols - 1u) / cols;
    let f = turn / 6.2831853 * f32(count);
    var k = (i32(floor(f)) + select(0, 1, fract(f) > pick)) % i32(count);
    if (k < 0) {
        k += i32(count);
    }
    let grid = vec2<f32>(f32(cols), f32(rows));
    let tile = vec2<f32>(f32(u32(k) % cols), f32(u32(k) / cols));
    return vec4<f32>((tile + clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998))) / grid, 1.0 / grid);
}

// A level of pictures from round a model: the view nearest the eye's bearing (its picture read at
// `uv`, with its slopes), its colour `c` cut out, its normal (the model's own, in its frame) turned
// by the instance.
fn impostor(in: VsOut, m: Material, c: vec4<f32>, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> GOut {
    if (c.a < m.alpha_cutoff) {
        discard;
    }
    var n = normalize(in.normal);
    if (m.tex_normal != NO_TEXTURE) {
        let t = textureSampleGrad(textures[m.tex_normal], samp_clamp, uv, dx * mip_scale(), dy * mip_scale()).rgb * 2.0 - 1.0;
        n = normalize(t.x * in.ax + t.y * in.ay + t.z * cross(in.ax, in.ay));
    }
    var bits = 0u;
    if ((m.flags & M_FOLIAGE) != 0u) {
        bits |= G_FOLIAGE;
    }
    // A room's card takes the room's light, never the sun.
    if ((in.cell & 0xFFFFFFu) != 0u) {
        bits |= G_INDOOR;
    }
    var g = pack(c.rgb, n, m.roughness, m.metal, 0.0, bits, in.material, in.cur, in.prev);
    g.object = in.object;
    return g;
}


// Relief: where the view meets a material's height, and how much of the key light
// (the sun, or the nearest lamp in a room or by night) reaches that point past the height.
struct Relief {
    uv: vec2<f32>,
    lit: f32,
    // 1 when the key light is a lamp.
    lamp: f32,
}

// Where the relief shows: whole within a share of the level's reach (`frame.relief.z`), gone by
// it, and flattened when a surface is seen nearly along it (its shift would grow without bound
// and tear).
const RELIEF_NEAR: f32 = 0.35;
const RELIEF_FLAT_AT: f32 = 0.1;
const RELIEF_FULL_AT: f32 = 0.45;
// How dark the height shades what stands in its light.
const RELIEF_SHADOW: f32 = 0.8;

// A material's height at `uv` (1 the surface, 0 its deepest), at mip `level`.
fn relief_height(m: Material, uv: vec2<f32>, level: f32, hold: u32) -> f32 {
    let t = pic_level(m.tex_height, uv, level, hold);
    return select(t.r, t.b, (m.flags & M_PACKED_SURFACE) != 0u);
}

// The light a surface's relief is shaded toward at `p` (xyz, toward it) and whether it is a lamp
// (w): in a room or by night, the nearest lamp lighting it most; else the sun (the moon by night).
fn key_light(p: vec3<f32>, indoor: bool) -> vec4<f32> {
    var best = 0.0;
    var dir = vec4<f32>(frame.sun_dir.xyz, 0.0);
    if (!has(F_LAMPS) || (!indoor && frame.sun_dir.w > 0.3)) {
        return dir;
    }
    for (var k = 0u; k < 4u; k++) {
        let l = frame.key_lamps[k];
        let d = l.xyz - p;
        let dist = length(d);
        if (l.w <= 0.0 || dist >= l.w || dist < 1e-3) {
            continue;
        }
        let x = dist / l.w;
        let e = frame.key_power[k] / (dist * dist) * (1.0 - x * x) * (1.0 - x * x);
        if (e > best) {
            best = e;
            dir = vec4<f32>(d / dist, 1.0);
        }
    }
    if (!indoor && best < frame.sun_light.r * max(frame.sun_dir.z, 0.0)) {
        return vec4<f32>(frame.sun_dir.xyz, 0.0);
    }
    return dir;
}

fn relief(m: Material, in: VsOut, n: vec3<f32>, wdx: vec3<f32>, wdy: vec3<f32>, dx: vec2<f32>,
          dy: vec2<f32>, hold: u32) -> Relief {
    var r: Relief;
    r.uv = in.uv;
    r.lit = 1.0;
    r.lamp = 0.0;
    if (!has(F_RELIEF) || (m.flags & M_HAS_HEIGHT) == 0u || frame.surfaces.x <= 0.0) {
        return r;
    }
    let perp2 = cross(wdy, n);
    let perp1 = cross(n, wdx);
    let det = dot(wdx, perp2);
    let to_eye = frame.camera.xyz - in.world;
    let dist = length(to_eye);
    let to = to_eye / max(dist, 1e-3);
    let facing = dot(to, n);
    let reach = frame.relief.z;
    let fade = (1.0 - smoothstep(reach * RELIEF_NEAR, reach, dist))
        * smoothstep(RELIEF_FLAT_AT, RELIEF_FULL_AT, facing);
    if (abs(det) < 1e-14 || fade <= 0.0) {
        return r;
    }
    // The picture's coordinates per metre along the surface.
    let per_u = (perp2 * dx.x + perp1 * dy.x) / det;
    let per_v = (perp2 * dx.y + perp1 * dy.y) / det;
    let depth_m = frame.surfaces.x * fade;
    let along = -(to - n * facing) / max(facing, RELIEF_FULL_AT) * depth_m;
    let span = vec2<f32>(dot(along, per_u), dot(along, per_v));
    let side = vec2<f32>(textureDimensions(textures[m.tex_height]));
    let level = max(0.0, 0.5 * log2(max(dot(dx * side, dx * side), dot(dy * side, dy * side))) + mip_bias());
    // March down the view until it passes under the height, then meet it between the steps.
    let steps = (8.0 + 24.0 * (1.0 - facing)) * frame.relief.x;
    var was_depth = 0.0;
    var was_under = 0.0;
    var depth = 0.0;
    var hit = 0.0;
    for (var k = 0; k < 32; k++) {
        let under = 1.0 - relief_height(m, in.uv + span * depth, level, hold);
        if (depth >= under || depth >= 1.0) {
            let a = was_under - was_depth;
            let b = depth - under;
            hit = mix(was_depth, depth, clamp(a / max(a + b, 1e-4), 0.0, 1.0));
            break;
        }
        was_depth = depth;
        was_under = under;
        depth += 1.0 / steps;
    }
    r.uv = in.uv + span * hit;
    // Walk from there toward the key light (ten steps, fewer below High): what of the height
    // stands above the ray shades it.
    let key = key_light(in.world, (in.cell & 0xFFFFFFu) != 0u);
    r.lamp = key.w;
    let l = key.xyz;
    let fl = dot(l, n);
    if (fl < 0.05 || hit <= 0.0) {
        return r;
    }
    let toward = (l - n * fl) / max(fl, 0.33) * depth_m;
    let lspan = vec2<f32>(dot(toward, per_u), dot(toward, per_v));
    var shade = 0.0;
    let walk = max(round(10.0 * frame.relief.x), 1.0);
    for (var k = 1; k <= 10; k++) {
        if (f32(k) > walk) {
            break;
        }
        let t = f32(k) / walk;
        let ray = hit * (1.0 - t);
        let under = 1.0 - relief_height(m, r.uv + lspan * hit * t, level, hold);
        shade = max(shade, (ray - under) * 7.0 * (1.0 - t * 0.5));
    }
    r.lit = 1.0 - RELIEF_SHADOW * clamp(shade, 0.0, 1.0) * fade;
    return r;
}

//#if natural-edges
// An outside corner near this pixel (corners.rs), metres: how deep the surface here lies under the
// other face (`b`) and that depth's change along the surface (`inward`) and into it (`c`, the
// cosine between the faces); how far along the edge it lies (`e`, `along`, `len`); the other face's
// normal, the corner's radius and how much its joints notch the outline.
struct Corner {
    b: f32,
    c: f32,
    e: f32,
    len: f32,
    inward: vec3<f32>,
    r: f32,
    along: vec3<f32>,
    notch: f32,
    other: vec3<f32>,
    // Its place in the pool.
    at: u32,
}

// What rounding the corners near a pixel makes of it.
struct Rounded {
    uv: vec2<f32>,
    lit: f32,
    lamp: f32,
    n: vec3<f32>,
    // On the arc, its faces (`arc_held`), else 0.
    arc: u32,
    // How far under the flat face the arc lies here, metres.
    sunk: f32,
    // The view passes the corner by.
    past: bool,
    // How far round toward the other face, 0 to 1.
    round: f32,
    // The picture's change across the pixel as it lies on the arc.
    dx: vec2<f32>,
    dy: vec2<f32>,
    // The other face's: its material (0 for none), its axes held, where it is read, its change
    // across the pixel, and the ways its u and v run.
    other: u32,
    hold: u32,
    other_uv: vec2<f32>,
    other_dx: vec2<f32>,
    other_dy: vec2<f32>,
    u: vec3<f32>,
    v: vec3<f32>,
}

// How deep a point `a` under one face and `b` under the other lies inside their corner rounded to
// `r` (below 0 outside it), and the shares of the two faces' normals there. `c`: the cosine between
// the faces.
fn corner_depth(a: f32, b: f32, c: f32, r: f32) -> vec3<f32> {
    let u = r - a;
    let v = r - b;
    let k = max(1.0 - c * c, 1e-3);
    let p = (u - c * v) / k;
    let q = (v - c * u) / k;
    if (p > 0.0 && q > 0.0) {
        return vec3<f32>(r - sqrt(max(p * u + q * v, 0.0)), p, q);
    }
    return select(vec3<f32>(b, 0.0, 1.0), vec3<f32>(a, 1.0, 0.0), a < b);
}

// How deep under the other face `k` a ray lies that starts at the pixel and goes `z` metres down
// and `z` times `side` along the surface; past the edge's ends, how far it is from it.
fn corner_under(k: Corner, side: vec3<f32>, z: f32) -> f32 {
    let b = k.b + z * (dot(side, k.inward) + k.c);
    let e = k.e + z * dot(side, k.along);
    let beyond = max(max(-e, e - k.len), 0.0);
    return select(b, length(vec2<f32>(max(b, 0.0), beyond)), beyond > 0.0);
}

// Whether a ray past the corner goes in and comes out between its edge's ends, not through the floor
// or the ceiling there, which has no sheet under the wall: there it would show nothing.
fn corner_open(k: Corner, side: vec3<f32>) -> bool {
    let e = k.e - k.b / min(dot(side, k.inward) + k.c, -1e-4) * dot(side, k.along);
    return min(e, k.e) >= 0.0 && max(e, k.e) <= k.len;
}

// A polygon's rounded corners: the first one's place in the pool, past any vertex an axis could be
// taken for, and how many.
fn corners_of(in: VsOut) -> vec2<u32> {
    return select(vec2<u32>(0u), vec2<u32>(in.ax.xy + 0.5), in.ax.x >= 2.0);
}

// The view into a surface with outside corners near: `relief`'s march with the corners taken off
// round, `plain` what `relief` made of it.
fn rounded(m: Material, in: VsOut, bent: vec3<f32>, plain: Relief, wdx: vec3<f32>, wdy: vec3<f32>,
           dx: vec2<f32>, dy: vec2<f32>, ldx: vec3<f32>, ldy: vec3<f32>, grow: f32, hold: u32) -> Rounded {
    var o: Rounded;
    o.uv = plain.uv;
    o.lit = plain.lit;
    o.lamp = plain.lamp;
    o.n = bent;
    o.dx = dx;
    o.dy = dy;
    let radius = frame.corners.x;
    let list = corners_of(in);
    let count = list.y;
    if (count == 0u || radius <= 0.0) {
        return o;
    }
    // The face itself, which the mesh's own normal may lean from.
    let flat = cross(wdx, wdy);
    let n = normalize(select(-flat, flat, dot(flat, bent) >= 0.0));
    let perp2 = cross(wdy, n);
    let perp1 = cross(n, wdx);
    let det = dot(wdx, perp2);
    if (abs(det) < 1e-14) {
        return o;
    }
    let to_eye = frame.camera.xyz - in.world;
    let dist = length(to_eye);
    let to = to_eye / max(dist, 1e-3);
    let facing = dot(to, n);
    let reach = frame.relief.z;
    var fade = 0.0;
    if (has(F_RELIEF) && (m.flags & M_HAS_HEIGHT) != 0u) {
        fade = (1.0 - smoothstep(reach * RELIEF_NEAR, reach, dist))
            * smoothstep(RELIEF_FLAT_AT, RELIEF_FULL_AT, facing);
    }
    let deep = frame.surfaces.x * fade;
    let side = -(to - n * facing) / max(facing, RELIEF_FULL_AT);
    // The two nearest corners the view comes near.
    var near = array<Corner, 2>();
    var gap = vec2<f32>(1e9);
    let first = list.x;
    let down = deep + radius * fade;
    for (var i = 0u; i < count; i++) {
        let g = corner_edges[first + i];
        let own = oct_decode(unpack2x16snorm(g.face));
        let other = oct_decode(unpack2x16snorm(g.other));
        let rel = (in.local - g.at) * grow;
        var k: Corner;
        k.b = -dot(rel, other);
        k.c = dot(own, other);
        k.r = min(radius, g.most * grow);
        let s = sqrt(max(1.0 - k.c * k.c, 1e-3));
        k.inward = (perp2 * -dot(ldx, other) + perp1 * -dot(ldy, other)) * grow / det;
        k.inward *= s / max(length(k.inward), 1e-4);
        let least = min(k.b, k.b + down * (dot(side, k.inward) + k.c));
        if (least > deep + k.r * (1.0 - min(k.c, 0.0)) || least >= gap.y) {
            continue;
        }
        k.len = g.len * grow;
        k.e = dot(rel, cross(own, other)) / s;
        if (max(-k.e, k.e - k.len) > deep + k.r) {
            continue;
        }
        k.other = n * k.c - k.inward;
        k.along = cross(n, k.other) / s;
        k.at = first + i;
        k.notch = smoothstep(0.0, 0.25, abs(dot(to, k.other)));
        if (least < gap.x) {
            near[1] = near[0];
            gap.y = gap.x;
            near[0] = k;
            gap.x = least;
        } else {
            near[1] = k;
            gap.y = least;
        }
    }
    if (gap.x > 1e8) {
        return o;
    }
    let corners = select(1, 2, gap.y < 1e8);
    // Where the view meets the stone, and how high its picture stands there.
    var z = 0.0;
    var h = 0.0;
    let per_u = (perp2 * dx.x + perp1 * dy.x) / det;
    let per_v = (perp2 * dx.y + perp1 * dy.y) / det;
    if (fade > 0.0 && frame.corners.y > 0.0) {
        let span = vec2<f32>(dot(side, per_u), dot(side, per_v));
        let size = vec2<f32>(textureDimensions(textures[m.tex_height]));
        let level = max(0.0, 0.5 * log2(max(dot(dx * size, dx * size), dot(dy * size, dy * size))) + mip_bias());
        let steps = max((12.0 + 24.0 * (1.0 - facing)) * frame.relief.x, 10.0);
        var was_z = 0.0;
        var was_f = -1e-4;
        var met = false;
        // Whether the view left through another face.
        var out = false;
        for (var i = 0; i <= 36; i++) {
            z = min(f32(i) / steps, 1.0) * down;
            h = deep * (1.0 - relief_height(m, in.uv + span * z, level, hold));
            var f = z - h;
            for (var j = 0; j < corners; j++) {
                let b = corner_under(near[j], side, z);
                if (b < 0.0 && dot(to, near[j].other) < 0.0) {
                    out = true;
                    o.past = o.past || corner_open(near[j], side);
                }
                f = min(f, corner_depth(z - h, b - h * near[j].notch, near[j].c, near[j].r * fade).x);
            }
            if (out) {
                return o;
            }
            if (f >= 0.0) {
                z = mix(was_z, z, clamp(-was_f / max(f - was_f, 1e-6), 0.0, 1.0));
                met = true;
                break;
            }
            was_z = z;
            was_f = f;
            if (f32(i) >= steps) {
                break;
            }
        }
        for (var j = 0; j < corners; j++) {
            let k = near[j];
            if (dot(to, k.other) >= 0.0) {
                continue;
            }
            // Down through the floor its edge stands on, before it met any stone.
            let e = k.e + z * dot(side, k.along);
            let under = k.e >= 0.0 && k.e <= k.len && (e < 0.0 || e > k.len);
            out = out || !met || under;
            o.past = o.past || (!met && corner_under(k, side, z) < deep && corner_open(k, side));
        }
        if (out) {
            return o;
        }
        o.uv = in.uv + span * z;
        h = deep * (1.0 - relief_height(m, o.uv, level, hold));
    }
    // The light rolls round the nearest corner's arc; not where the arc is thinner than a pixel.
    var most = 1e9;
    var on = 0;
    for (var j = 0; j < corners; j++) {
        let k = near[j];
        let d = corner_depth(max(z - h, 0.0), corner_under(k, side, z) - h * k.notch, k.c, k.r);
        if (d.x < most) {
            most = d.x;
            on = j;
            let pixel = abs(dot(wdx, k.inward)) + abs(dot(wdy, k.inward));
            let share = d.z / max(d.y + d.z, 1e-6);
            let sure = min(4.0 * share, 1.0) * smoothstep(0.7, 2.0, k.r / max(pixel, 1e-6));
            o.n = normalize(mix(bent, normalize(n * d.y + k.other * d.z), sure));
            // The grooves' own shade is the flat face's: gone where the other's would take over.
            o.lit = mix(plain.lit, 1.0, min(2.0 * share, 1.0));
            o.arc = 0u;
            o.sunk = 0.0;
            if (d.z > 0.0) {
                o.arc = arc_held(n, k.other);
                o.sunk = max(z - h, 0.0);
            }
        }
    }
    let k = near[on];
    let e = k.e + z * dot(side, k.along);
    if (e < 0.0 || e > k.len) {
        return o;
    }
    // Where the point met lies on the other face, as that face's own pixels find it; `own` and
    // `its` are how far in from the edge it is along each, `ends` where the arc ends on both.
    let s = sqrt(max(1.0 - k.c * k.c, 1e-3));
    let b = k.b + z * (dot(side, k.inward) + k.c);
    let into = (k.other * k.c - n) / s;
    let px = wdx - to * (dot(wdx, o.n) / max(dot(to, o.n), ARC_EDGE_ON));
    let py = wdy - to * (dot(wdy, o.n) / max(dot(to, o.n), ARC_EDGE_ON));
    o.dx = vec2<f32>(dot(px, per_u), dot(px, per_v));
    o.dy = vec2<f32>(dot(py, per_u), dot(py, per_v));
    let own = (b - k.c * z) / s;
    let its = (z - k.c * b) / s;
    let ends = k.r * (1.0 - k.c) / s;
    // A shallow corner's arc is short: the pictures meet over as much of the wall as a square one's.
    o.round = 0.5 + 0.5 * clamp((its - own) / ((1.0 + k.c) * max(max(ends, k.r), 1e-4)), -1.0, 1.0);
    let g = corner_picture(k.at, e / k.len);
    o.other = g.material;
    o.hold = g.hold;
    let along = g.along / grow;
    let inner = g.into / grow;
    o.other_uv = g.uv + along * e + inner * (its - max(own - ends, 0.0) * (1.0 - k.c));
    o.other_dx = along * dot(px, k.along) + inner * dot(px, into);
    o.other_dy = along * dot(py, k.along) + inner * dot(py, into);
    o.u = k.along * along.x + into * inner.x;
    o.v = k.along * along.y + into * inner.y;
    return o;
}

// The least a rounded corner faces the eye for its picture's change across a pixel (a cosine).
const ARC_EDGE_ON: f32 = 0.15;
// How far a picture's height carries it over its neighbour's across a corner, and how softly.
const ARC_HEIGHTS: f32 = 0.4;
const ARC_SOFT: f32 = 0.45;

// The level a height is read at for a change `dx`, `dy` across the pixel.
fn height_level(m: Material, dx: vec2<f32>, dy: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(textures[m.tex_height]));
    return max(0.0, 0.5 * log2(max(dot(dx * size, dx * size), dot(dy * size, dy * size))) + mip_bias());
}

// The other face's share of the pixel round a corner, the higher stone over the lower: the same
// from both its faces.
fn corner_share(m: Material, r: Rounded, hold: u32) -> f32 {
    if (r.other == 0u || r.round <= 0.5 - 0.5 * (ARC_HEIGHTS + ARC_SOFT)) {
        return 0.0;
    }
    let o = materials[r.other - 1u];
    let both = M_HAS_BASE | M_HAS_HEIGHT | M_PACKED_SURFACE;
    if ((o.flags & m.flags & both) != both) {
        return 0.0;
    }
    let own = 1.0 - r.round + ARC_HEIGHTS * relief_height(m, r.uv, height_level(m, r.dx, r.dy), hold);
    let its = r.round + ARC_HEIGHTS * relief_height(o, r.other_uv, height_level(o, r.other_dx, r.other_dy), r.hold);
    return smoothstep(-ARC_SOFT, ARC_SOFT, its - own);
}

//#end
// A void's layers, nearest first: each one's share of the colour, the way it drifts (whole repeats
// over the clock's wrap at a whole drift), and for the far ones the repeats across the span
// looking straight down shows.
const VOID_WEIGHT: vec3<f32> = vec3<f32>(0.6, 0.35, 0.25);
const VOID_WAYS: array<vec2<f32>, 3> = array<vec2<f32>, 3>(
    vec2<f32>(1.0, 0.0), vec2<f32>(0.0, -1.0), vec2<f32>(-1.0, 1.0));
const VOID_FAR: vec3<f32> = vec3<f32>(0.0, 1.2, 0.7);
// The flattest a void's near layer is seen at, as the dot of the view and its face: its shift
// grows without bound nearer along it.
const VOID_FLAT: f32 = 0.1;
// Metres over a void the eye stands that its layers keep their size for.
const VOID_EYE: f32 = 1.7;
// Steps a radian of a wall's bearing is snapped to (quarter degrees).
const VOID_SNAP: f32 = 229.18312;

// A void's part of its picture (`void_rect_word`): left, top, width and height in parts of it.
fn void_rect(m: Material) -> vec4<f32> {
    let w = m.tex_metal;
    return vec4<f32>(f32(w & 255u), f32((w >> 8u) & 255u), f32((w >> 16u) & 255u), f32(w >> 24u)) / 255.0;
}

// Whether the picture's place `uv` opens onto the void.
fn in_void(m: Material, uv: vec2<f32>) -> bool {
    let r = void_rect(m);
    let p = fract(uv);
    return all(p >= r.xy) && all(p <= r.xy + r.zw);
}

// Where a void (`VIEWS_VOID`) is seen at this pixel, in repeats of its picture. Its picture is laid
// along the polygon's own flat face (not the mesh's smoothed normal), so tiles lying in one plane
// are one surface over it, one repeat `emissive.w` metres across and up
// it in the picture's own proportion. xy: its near layer, a plane `emissive.y` metres down, grown
// by how much farther that lies than the surface from an eye `VOID_EYE` over it, so its clouds keep
// their size. zw: the far layers, at no distance at all, by the way the eye looks through the
// surface alone (its stereographic projection, which keeps shapes whole at every slant), one
// repeat to the span looking straight down shows. Worked out for every pixel, so its change across
// the pixel can be taken where it is drawn.
fn void_place(m: Material, in: VsOut, bent: vec3<f32>, wdx: vec3<f32>, wdy: vec3<f32>) -> vec4<f32> {
    let flat = normalize(cross(wdx, wdy));
    let n = select(-flat, flat, dot(flat, bent) >= 0.0);
    // A wall is laid along its own level bearing, snapped to quarter degrees so the pixels' noisy
    // faces agree (a wall at 45 degrees ties the world's axes); a floor along the world's.
    var ax = vec3<f32>(1.0, 0.0, 0.0);
    var ay = vec3<f32>(0.0, 1.0, 0.0);
    if (abs(n.z) < max(abs(n.x), abs(n.y))) {
        let bearing = round(atan2(n.y, n.x) * VOID_SNAP) / VOID_SNAP;
        ax = vec3<f32>(-sin(bearing), cos(bearing), 0.0);
        ay = vec3<f32>(0.0, 0.0, 1.0);
    }
    // Every pixel works this out, a picture or none.
    var side = vec2<f32>(1.0);
    if ((m.views & VIEWS_VOID) != 0u && (m.flags & M_HAS_BASE) != 0u) {
        side = vec2<f32>(textureDimensions(textures[m.tex_base]));
    }
    let shape = vec2<f32>(1.0, side.x / max(side.y, 1.0));
    let per_m = shape / max(m.emissive.w, 0.1);
    let to = normalize(frame.camera.xyz - in.world);
    let seen = dot(to, n);
    let d = m.emissive.y;
    let slide = -(to - n * seen) / max(seen, VOID_FLAT);
    let near = (vec2<f32>(dot(in.world, ax), dot(in.world, ay)) + vec2<f32>(dot(slide, ax), dot(slide, ay)) * d)
        * per_m / (1.0 + d / VOID_EYE);
    let far = -vec2<f32>(dot(to, ax), dot(to, ay)) / (1.0 + max(seen, 0.0)) * shape;
    return vec4<f32>(near, far);
}

// A void's colour (`VIEWS_VOID`) from where it is seen (`void_place`, `at`) and that place's
// change across the pixel (`gx`, `gy`): its near layer and its far ones, each drifting its own way
// at `emissive.z` repeats a second, the farther the dimmer. A void in part of its picture repeats
// that part mirrored, so its edges meet.
fn void_colour(m: Material, at: vec4<f32>, gx: vec4<f32>, gy: vec4<f32>) -> vec4<f32> {
    let r = void_rect(m);
    let whole = all(r.zw > vec2<f32>(0.995));
    let t = frame.shore.z;
    var c = vec3<f32>(0.0);
    var a = 1.0;
    for (var k = 0; k < 3; k++) {
        var q = at.xy;
        var qx = gx.xy;
        var qy = gy.xy;
        if (k > 0) {
            q = at.zw * VOID_FAR[k];
            qx = gx.zw * VOID_FAR[k];
            qy = gy.zw * VOID_FAR[k];
        }
        q += VOID_WAYS[k] * m.emissive.z * t;
        if (!whole) {
            q = r.xy + (1.0 - abs(1.0 - 2.0 * fract(q * 0.5))) * r.zw;
            qx *= r.zw;
            qy *= r.zw;
        }
        let p = pic_grad(m.tex_base, q, qx, qy, 0u);
        c += p.rgb * VOID_WEIGHT[k];
        if (k == 0) {
            a = p.a;
        }
    }
    return vec4<f32>(c, a);
}

@fragment
fn fs_object(in: VsOut, @builtin(front_facing) front: bool) -> GOut {
    var g = object_surface(in, front, in.extra);
    // The skin a hood keeps, shaded by the hood round it (`shade_inside`).
    g.albedo = vec4<f32>(g.albedo.rgb * (1.0 - INSIDE_SHADE * inside_shade(in.shade)), g.albedo.a);
    return g;
}

//#if natural-edges
// `GOut` with the depth of a rounded corner's arc, never nearer than the flat face's.
struct CornerOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec2<f32>,
    @location(2) material: vec4<f32>,
    @location(3) motion: vec2<f32>,
    @location(4) id: u32,
    @location(5) object: u32,
    @builtin(frag_depth) depth: f32,
}

// The depth `object_surface` found for a rounded corner.
var<private> drawn_depth: f32;

@fragment
fn fs_corner(in: VsOut, @builtin(front_facing) front: bool) -> CornerOut {
    drawn_depth = in.clip.z;
    let g = object_surface(in, front, in.extra);
    return CornerOut(g.albedo, g.normal, g.material, g.motion, g.id, g.object, drawn_depth);
}

//#end
// What glows on a piece of a model that wakes is painted bright: while it does not glow, its paint
// has these shares of its lightness and saturation (sRGB), in full from this much of its glow map.
const UNWOKEN_LIGHT: f32 = 0.38;
const UNWOKEN_SATURATION: f32 = 0.35;
const UNWOKEN_FULL: f32 = 0.45;

// The linear colour `c` of such paint, `k` of the way to its dullest.
fn unwoken_paint(c: vec3<f32>, k: f32) -> vec3<f32> {
    let s = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    let l = 0.5 * (max(s.r, max(s.g, s.b)) + min(s.r, min(s.g, s.b)));
    let low = l * UNWOKEN_LIGHT;
    // The most a colour of each lightness spreads.
    let spread = (1.0 - abs(2.0 * low - 1.0)) / max(1.0 - abs(2.0 * l - 1.0), 1e-3);
    let dull = max(low + (s - l) * spread * UNWOKEN_SATURATION, vec3<f32>(0.0));
    return pow(mix(s, dull, k), vec3<f32>(2.2));
}

// Each effect only some surfaces use stands behind its gate, `FX_…` (object_shaders.rs, which says
// how to add one): a pipeline whose surfaces never use it shuts the gate, and is cheaper for it.
// `hold`: the axes the polygon's picture is held to its edge along (`HOLD_U`, `HOLD_V`), the wear
// over it from `WEAR_HELD`, and whether it is a leaf card's one triangle (`LEAF_CARD`).
fn object_surface(in: VsOut, front: bool, hold: u32) -> GOut {
    if (screened(in.clip.xy, in.fade) || dissolved(in.local, in.cell >> 24u, in.clip.xy)
        || (FX_GROUND_COPY && !blend_kept(in.shade, in.world.xy)) || off_card(in.uv, hold)) {
        discard;
    }
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let wdx = dpdx(in.world);
    let wdy = dpdy(in.world);
    // The object's scale, from how far the world moves for a step across its own model.
    let ldx = dpdx(in.local);
    let ldy = dpdy(in.local);
    let grow = sqrt(max(dot(wdx, wdx) + dot(wdy, wdy), 1e-20) / max(dot(ldx, ldx) + dot(ldy, ldy), 1e-20));
    let m = materials[in.material];
    if ((FX_WEB_CARD && web_card_hidden(m.flags)) || (FX_LIP && lip_hidden(m))) {
        discard;
    }
    let card = FX_FAR_PICTURE && (m.flags & M_IMPOSTOR) != 0u;
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    let face_n = n;
    // Where a void is seen from and its change across the pixel, taken here where every pixel
    // takes it (`void_place`); only a void's pixels use them.
    var void_at = vec4<f32>(0.0);
    var void_dx = vec4<f32>(0.0);
    var void_dy = vec4<f32>(0.0);
    if (FX_VOID) {
        void_at = void_place(m, in, n, wdx, wdy);
        void_dx = dpdx(void_at);
        void_dy = dpdy(void_at);
    }
    if (FX_VISTA) {
        // The eye's ray across the pane, up and in behind it.
        let ray = normalize(in.world - frame.camera.xyz);
        let across = normalize(vec3<f32>(-n.y, n.x + 1e-9, 0.0));
        let d = vec3<f32>(dot(ray, across), ray.z, -dot(ray, n));
        let ddx = dpdx(d);
        let ddy = dpdy(d);
        // A face's edge slot shares these bits too.
        if ((m.views & VIEWS_VISTA) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u) {
            let v = vista(m, in.uv, d, dx, dy, ddx, ddy);
            let on = vec4<f32>(ray * v.near * grow, 0.0);
            let bits = select(0u, G_INDOOR, (in.cell & 0xFFFFFFu) != 0u) | select(0u, G_MOVES, (in.fade >> 31u) != 0u);
            var g = pack(v.c, n, 1.0, 0.0, 1.0, bits, in.material,
                         in.cur + frame.view_proj * on, in.prev + frame.prev_view_proj * on);
            g.id |= select(0u, ID_MOVES, (bits & G_MOVES) != 0u);
            g.object = in.object;
            return g;
        }
    }
    // Every picture is read where the view meets the height (the surface's own place without one).
    // A card's picture is its view's tile. Both are read at the one place below: with a place each, a
    // Radeon RX 6800 faulted on the cover's plants, under Direct3D 12 and Vulkan alike.
    var at = Relief(in.uv, 1.0, 0.0);
    var tile = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    // Retail's acid drawn as ooze, and its lava drawn live, take none of a pack material's maps.
    let ooze_on = FX_OOZE && m.kind == KIND_OOZE && has(F_OOZE) && !card;
    let lava_on = FX_LAVA && m.kind == KIND_LAVA && has(F_OOZE) && !card;
    let live = ooze_on || lava_on;
    if (card) {
        tile = impostor_uv(m, in.uv, in.turn, door(in.clip.xy + vec2<f32>(37.0, 91.0)));
        at.uv = tile.xy;
    } else if (FX_HEIGHT && !live) {
        at = relief(m, in, n, wdx, wdy, dx, dy, hold);
    }
//#if natural-edges
    var arc = 0u;
    // Round a corner, the picture's change across the pixel, and the other face's share.
    var gx = dx;
    var gy = dy;
    var past = 0.0;
    var r: Rounded;
    if (FX_CORNER && !card && !live) {
        r = rounded(m, in, n, at, wdx, wdy, dx, dy, ldx, ldy, grow, hold);
        if (r.past) {
            discard;
        }
        at.uv = r.uv;
        at.lit = r.lit;
        arc = r.arc;
        n = r.n;
        gx = r.dx;
        gy = r.dy;
        past = corner_share(m, r, hold);
        // Where the view meets the arc, down along it from the flat face.
        let to = normalize(frame.camera.xyz - in.world);
        let clip = frame.view_proj * vec4<f32>(in.world - to * (r.sunk / max(dot(to, face_n), RELIEF_FULL_AT)), 1.0);
        drawn_depth = select(in.clip.z, min(clip.z / clip.w, in.clip.z), r.sunk > 0.0);
    }
//#end
    // A face's edge slot shares the views word's high bits ([`MaterialRecord::brews`]).
    let brew = FX_BREW && (m.views & VIEWS_BREW) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u;
    var uv = at.uv;
    if (brew) {
        uv = brew_flow(uv, m.emissive.z);
    }
    // A face's edge slot shares these bits too.
    let void_on = FX_VOID && (m.views & VIEWS_VOID) != 0u && (m.flags & (M_IMPOSTOR | M_FACE | M_TINTED_ICE)) == 0u
        && !card && !live && in_void(m, uv);
    var c = m.base_color;
    // An untextured surface's pack material, laid along the world's axes at the object's scale.
    let projected = FX_PROJECTED && (m.flags & M_PROJECTED) != 0u;
    var tw = vec3<f32>(0.0);
    if (FX_PROJECTED) {
        tw = tri_weights(n);
    }
    let pp = in.world / grow;
    let pdx = wdx / grow;
    let pdy = wdy / grow;
    if ((m.flags & M_HAS_BASE) != 0u) {
        if (projected) {
            c *= tri_pic(m.tex_base, pp, pdx, pdy, m.alpha_cutoff, tw);
        } else if (void_on) {
            c *= void_colour(m, void_at, void_dx, void_dy);
        } else {
//#if natural-edges
            c *= pic_grad(m.tex_base, uv, gx * tile.zw, gy * tile.zw, select(hold, 3u, card));
        }
    }
    if (FX_CORNER && past > 0.0) {
        let o = materials[r.other - 1u];
        let pic = o.base_color.rgb * pic_grad(o.tex_base, r.other_uv, r.other_dx, r.other_dy, r.hold).rgb;
        c = vec4<f32>(mix(c.rgb, pic, past), c.a);
//#else
            c *= pic_grad(m.tex_base, uv, dx * tile.zw, dy * tile.zw, select(hold, 3u, card));
        }
//#end
    }
    if (card) {
        return impostor(in, m, c, uv, dx * tile.zw, dy * tile.zw);
    }
    var face = Face(c, 0.0, 0.0, 0.0, vec3<f32>(0.0, 0.0, 1.0), 0.0, 0.0);
    if (FX_FACE && (m.flags & M_FACE) != 0u) {
        face = face_detail(m, c, uv, dx, dy, hold, in.local, wdx, wdy, in.border);
        c = face.c;
    }
    if ((m.flags & M_CUTOUT) != 0u && c.a < m.alpha_cutoff) {
        discard;
    }
    if (FX_OVERLAY && in.shade >= SHADE_OVERLAY && !overlay_kept(m, in.shade - 6.0, uv, dx, dy, hold, in.clip.xy)) {
        discard;
    }
    if ((m.flags & M_HAS_NORMAL) != 0u && !live) {
        // A pack material's bend on a retail picture is depth mapping's.
        let k = select(1.0, frame.relief.y, (m.flags & M_PACKED_SURFACE) != 0u);
        if (projected) {
            n = tri_bend(m.tex_normal, pp, pdx, pdy, m.alpha_cutoff, tw, n, k);
        } else {
//#if natural-edges
            let t = pic_grad(m.tex_normal, uv, gx, gy, hold).rg;
            n = bend(n, unpack_normal(0.5 + (t - 0.5) * k), wdx, wdy, dx, dy);
        }
    }
    if (FX_CORNER && past > 0.0) {
        let o = materials[r.other - 1u];
        var its = r.n;
        if ((o.flags & M_HAS_NORMAL) != 0u) {
            let rg = pic_grad(o.tex_normal, r.other_uv, r.other_dx, r.other_dy, r.hold).rg;
            let t = unpack_normal(0.5 + (rg - 0.5) * frame.relief.y);
            let u = r.u - r.n * dot(r.u, r.n);
            let v = r.v - r.n * dot(r.v, r.n);
            let s = inverseSqrt(max(max(dot(u, u), dot(v, v)), 1e-20));
            its = normalize(u * s * t.x - v * s * t.y + r.n * t.z);
        }
        n = normalize(mix(n, its, past));
//#else
            let t = pic_grad(m.tex_normal, uv, dx, dy, hold).rg;
            n = bend(n, unpack_normal(0.5 + (t - 0.5) * k), wdx, wdy, dx, dy);
        }
//#end
    }
    var rough = m.roughness;
    var metal = m.metal;
    var occlusion = 1.0;
    if ((m.flags & M_HAS_ROUGH_METAL) != 0u && !live) {
        var rm: vec4<f32>;
        if (projected) {
            rm = tri_pic(m.tex_rough_metal, pp, pdx, pdy, m.alpha_cutoff, tw);
        } else {
//#if natural-edges
            rm = pic_grad(m.tex_rough_metal, uv, gx, gy, hold);
        }
        if (FX_CORNER && past > 0.0) {
            let o = materials[r.other - 1u];
            if ((o.flags & M_HAS_ROUGH_METAL) != 0u) {
                rm = mix(rm, pic_grad(o.tex_rough_metal, r.other_uv, r.other_dx, r.other_dy, r.hold), past);
            }
//#else
            rm = pic_grad(m.tex_rough_metal, uv, dx, dy, hold);
//#end
        }
        if ((m.flags & M_PACKED_SURFACE) != 0u) {
            // A pack material's surface: roughness, occlusion, height.
            rough = rm.r;
            occlusion = rm.g;
        } else {
            rough = rm.g;
            metal = rm.b;
        }
    }
    // A mirror is all metal.
    if (m.kind == KIND_MIRROR || m.kind == KIND_PLAIN_MIRROR) {
        metal = 1.0;
    }
    // A face: its relief, its eyes wet and its skin soft; the metal channel carries how much is
    // skin, for the lighting's light through skin (a face is never a metal).
    if (FX_FACE && (m.flags & M_FACE) != 0u) {
        n = bend(n, face.t, wdx, wdy, dx, dy);
        rough = mix(rough, face.rough, face.region);
        metal = face.skin;
    }
    // A metal map: a metal only where it says, its picture brightened there alone.
    if (FX_METAL_MAP && (m.flags & M_HAS_METAL) != 0u && (m.flags & M_FACE) == 0u) {
        let k = textureSampleGrad(textures[m.tex_metal], samp_repeat, uv, dx * mip_scale(), dy * mip_scale()).r;
        metal *= k;
        c = vec4<f32>(c.rgb * mix(1.0, m.emissive.w, k), c.a);
    }
    if (FX_OCCLUSION_MAP && (m.flags & (M_HAS_OCCLUSION | M_PACKED_SURFACE)) == M_HAS_OCCLUSION && !live) {
        occlusion = pic_grad(m.tex_occlusion, uv, dx, dy, hold).r;
    }
    var heat = vec2<f32>(0.0);
    if (FX_MOLTEN && (m.kind == KIND_MOLTEN || (m.kind == KIND_LAVA && !lava_on))) {
        heat = molten_heat(c.rgb);
    }
    if (lava_on) {
        let lv = lava(live_at(m, face_n, in.world.xy, in.local.z), n, wdx, wdy);
        c = vec4<f32>(lv.c, c.a);
        n = lv.n;
        rough = lv.rough;
        heat = molten_heat(c.rgb);
    }
    // A map's occlusion darkens the colour itself: the G-buffer has no channel for it.
    c = vec4<f32>(c.rgb * mix(occlusion, 1.0, heat.x), c.a);
    // Wear Patterns' stain over a dungeon's or a building's surfaces, darkening as a black layer
    // at its strength would over the picture's sRGB: the rooms' own, or the outside's, whose faces
    // looking up are its roofs.
    // Read from `hold`: the cover passes none, its `extra` being its tint.
    let wear = (hold >> WEAR_HELD) & 3u;
    if (FX_WEAR && wear != 0u) {
        let row = select(wear - 1u, 3u, wear == 3u && face_n.z > WEAR_ROOF_UP);
        let w = frame.weathering[row];
        if (w.y > 0.0) {
            let d = weathering(w, in.world, face_n, wdx, wdy, in.local.z);
            if ((bitcast<u32>(w.w) & WEATHER_SHOW) != 0u) {
                c = vec4<f32>(mix(c.rgb, vec3<f32>(0.9, 0.02, 0.02), min(d * 1.5, 1.0)), c.a);
            } else {
                c = vec4<f32>(c.rgb * pow(1.0 - w.y * d, 2.2), c.a);
            }
        }
    }
    var bits = 0u;
    if ((m.flags & M_WATER) != 0u) {
        bits |= G_WATER;
    }
    if ((m.flags & M_FOLIAGE) != 0u) {
        bits |= G_FOLIAGE;
    }
    if ((in.cell & 0xFFFFFFu) != 0u) {
        bits |= G_INDOOR;
    }
    if (at.lamp > 0.5) {
        bits |= G_KEY_LAMP;
    }
    if ((in.fade >> 31u) != 0u) {
        bits |= G_MOVES;
    }
    // How much of its own glow a piece of a model that wakes shows; whole elsewhere.
    let woken = 1.0 + min(in.border, 0.0);
    var emissive = m.emissive.x * woken;
    if (FX_NIGHT_GLOW) {
        let windowed = night_lit(c.rgb, emissive, m.flags);
        c = vec4<f32>(windowed.rgb, c.a);
        emissive = windowed.w;
    }
    // A glow map (a pack model's emissive picture too): its share of a full texel's glow where it
    // says, by its brightest channel, glowing past white over the picture lit as it is
    // (`glow_map_light`); nowhere else.
    if (FX_GLOW_MAP && glow_mapped(m)) {
        let g = textureSampleGrad(textures[m.tex_metal], samp_repeat, uv, dx * mip_scale(), dy * mip_scale()).rgb;
        // Beside a metal map, in green (the metal is in red).
        let k = select(max(g.r, max(g.g, g.b)), g.g, (m.flags & M_HAS_METAL) != 0u);
        emissive = saturate(k * m.emissive.x / GLOW_MAP_MOST) * woken;
        if (woken < 1.0) {
            let shown = select(luma(g), g.g, (m.flags & M_HAS_METAL) != 0u);
            c = vec4<f32>(unwoken_paint(c.rgb, saturate(shown / UNWOKEN_FULL) * (1.0 - woken)), c.a);
        }
        if (emissive > 0.0) {
            bits |= G_GLOWS;
        }
    }
    // A face whose eyes glow (`eye_light`).
    if (FX_FACE && eyes_lit(m)) {
        emissive = sqrt(face.glow);
        // How white it is, where the skin round the eye is already whole.
        metal = max(metal, face.white);
        if (face.glow > 0.0) {
            bits |= G_GLOWS;
        }
    }
    // A glow that blinks, faintly lit between its blinks as a bulb's filament is.
    if (FX_BLINK && (m.views & VIEWS_BLINK) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u && m.emissive.y > 0.0) {
        let f = fract(frame.shore.z / m.emissive.y + m.emissive.z);
        emissive *= select(BLINK_DIM, 1.0, f < m.emissive.w);
    }
    if (brew) {
        let b = brew_bubbles(uv, m.emissive.w);
        c = vec4<f32>(c.rgb * (1.0 + BREW_BUBBLE_BRIGHT * b.x), c.a);
        n = normalize(n + vec3<f32>(b.yz, 0.0));
        if (m.emissive.y > 0.0) {
            c = vec4<f32>(hue_turn(c.rgb, 2.0 * PI * frame.shore.z / m.emissive.y), c.a);
        }
    }
    if (FX_MOLTEN && heat.x > 0.0) {
        let glow = molten_glow(heat, in.world.xy);
        c = vec4<f32>(mix(c.rgb, glow.rgb, heat.x), c.a);
        emissive = max(emissive, glow.w);
        bits |= G_GLOWS;
    }
    if (ooze_on) {
        let o = ooze(c.rgb, m.tex_base, n, live_at(m, face_n, in.world.xy, in.local.z), wdx, wdy);
        c = vec4<f32>(o.c, c.a);
        n = o.n;
        rough = o.rough;
    }
    if (FX_POLISH && (m.flags & M_POLISHED) != 0u) {
        let s = polish_sheen(n, normalize(frame.camera.xyz - in.world), (in.cell & 0xFFFFFFu) != 0u);
        if (s > 0.01) {
            emissive = max(emissive, s);
            bits |= G_GLOWS;
        }
    }
    // Rougher where the normal turns within the pixel, so a highlight spreads over the pixel
    // rather than popping between frames; water keeps its own glints.
    let held = pixel_rough(n, rough);
    if ((bits & G_WATER) == 0u) {
        rough = held;
    }
    var g = pack(c.rgb, n, rough, metal, emissive, bits, in.material, in.cur, in.prev);
    g.albedo.a = at.lit;
    g.id |= select(0u, ID_MOVES, (bits & G_MOVES) != 0u);
//#if natural-edges
    g.id |= arc << ID_ARC;
//#end
    g.object = in.object;
    return g;
}

// `rough` widened by how far the normal `n` turns across the pixel (Tokuyoshi and Kaplanyan's
// specular anti-aliasing, the widening held to 0.18 of alpha squared).
fn pixel_rough(n: vec3<f32>, rough: f32) -> f32 {
    let dx = dpdx(n);
    let dy = dpdy(n);
    let spread = min(0.5 * (dot(dx, dx) + dot(dy, dy)), 0.18);
    let a = rough * rough;
    return sqrt(sqrt(min(a * a + spread, 1.0)));
}

// How much brighter a brew's bubble skin is than the liquid round it.
const BREW_BUBBLE_BRIGHT: f32 = 1.6;

// How much of its glow a blinking bulb keeps between its blinks.
const BLINK_DIM: f32 = 0.08;

// A brew's picture stirred `swirl` hard on the clock (frame.shore.z, seconds in a ten-minute wrap,
// which every period here divides and whose drift is whole repeats of the picture).
fn brew_flow(uv: vec2<f32>, swirl: f32) -> vec2<f32> {
    let t = frame.shore.z;
    let w = vec2<f32>(
        sin(2.0 * PI * (uv.y * 1.5 + t / 12.0)),
        cos(2.0 * PI * (uv.x * 1.5 + t / 15.0)),
    );
    return uv + swirl * (0.04 * w + vec2<f32>(t / 60.0, -t / 75.0));
}

fn brew_hash(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}

// A brew boiling `boil` hard: each cell of a grid over the picture holds a bubble that swells
// and bursts on a life of its own. Its skin's brightness at `uv` and how it tilts the surface.
fn brew_bubbles(uv: vec2<f32>, boil: f32) -> vec3<f32> {
    if (boil <= 0.0) {
        return vec3<f32>(0.0);
    }
    let p = uv * 4.0;
    let cell = floor(p);
    var out = vec3<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let k = cell + vec2<f32>(f32(i), f32(j));
            let h = brew_hash(k);
            // A share of the cells boil at once, more the harder it boils.
            if (h.y > boil * 0.8 + 0.1) {
                continue;
            }
            let life = fract(frame.shore.z / 1.2 + h.x);
            let centre = k + 0.25 + 0.5 * brew_hash(k + 17.0);
            let r = 0.08 + 0.32 * life * (0.6 + 0.4 * h.y);
            let d = p - centre;
            let dist = length(d);
            let skin = exp(-squared((dist - r) / 0.04)) * smoothstep(1.0, 0.9, life);
            let dome = select(0.0, 1.0 - dist / r, dist < r) * (1.0 - life);
            out.x += skin * 0.8 + dome * 0.5;
            out = vec3<f32>(out.x, out.yz + d / max(dist, 1e-3) * (skin * 0.25 + dome * 0.4));
        }
    }
    return out;
}

// Where the acid's ooze or the lava is laid at `world` (xy, metres): down a lip's side (`face_n`
// its face, `local_z` the height in its model), as far out as the lip has dropped from its top.
fn live_at(m: Material, face_n: vec3<f32>, world: vec2<f32>, local_z: f32) -> vec2<f32> {
    if ((m.views & VIEWS_LIP) == 0u) {
        return world;
    }
    let side = length(face_n.xy);
    return world + face_n.xy / max(side, 1e-3) * max(m.emissive.y - local_z, 0.0) * smoothstep(0.0, 0.2, side);
}

// Whether `m` is retail's acid's or lava's lip while they are not drawn live: not drawn.
fn lip_hidden(m: Material) -> bool {
    return (m.views & VIEWS_LIP) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u && !has(F_OOZE);
}

// Retail's acid drawn as ooze (`KIND_OOZE`): its picture's lime lumps, dark green between them and
// pale gloss on their rims, drawn live. Each lump swells out of the ooze, runs into its neighbours
// and collapses, leaving a ring. Every size here divides a block (192 m) and the noise repeats each
// block, so render space's origin moving by whole blocks leaves it in place; every period divides
// the clock's ten-minute wrap (frame.shore.z).
// The lumps' two grids, metres, and their reach on each, the least and the most (the edge shows at
// about half of it); how far a lump drifts over its life; the share of its life it swells for
// before it pops, receding at once; the share of its next life its dimple takes to fill.
const OOZE_CELL = vec2<f32>(0.96, 0.64);
const OOZE_REACH = vec4<f32>(0.56, 1.0, 0.3, 0.6);
const OOZE_DRIFT: f32 = 0.15;
const OOZE_SWELLS_FOR: f32 = 0.93;
const OOZE_FILLS_FOR: f32 = 0.12;
// The noise that bends the lumps' outlines, coarse and fine: metres across, seconds to change, how
// far it bends.
const OOZE_BEND = vec3<f32>(1.2, 20.0, 0.32);
const OOZE_WOBBLE = vec3<f32>(0.32, 10.0, 0.07);
// The grain over the lumps and the valleys: metres across, and how much it darkens.
const OOZE_GRAIN = vec2<f32>(0.12, 0.35);
// The picture's colours, linear, from the valleys' deepest to the lumps' gloss (end of retail's
// picture, whose mean is `OOZE_MEAN`; another era's palette scales them by its own mean).
const OOZE_DEEP = vec3<f32>(0.022, 0.1, 0.004);
const OOZE_VALLEY = vec3<f32>(0.043, 0.178, 0.0095);
const OOZE_EDGE = vec3<f32>(0.133, 0.42, 0.029);
const OOZE_BODY = vec3<f32>(0.35, 0.88, 0.031);
const OOZE_TOP = vec3<f32>(0.51, 0.965, 0.07);
const OOZE_GLOSS = vec3<f32>(0.74, 0.99, 0.36);
const OOZE_MEAN = vec3<f32>(0.216, 0.509, 0.035);
// Where a lump's gloss lies: the side of its rim toward `OOZE_LIT` across the surface.
const OOZE_LIT = vec2<f32>(-0.6, 0.8);
// The pixel's width, metres, over which the lumps give way to retail's picture far off.
const OOZE_FAR = vec2<f32>(0.05, 0.14);

// Four hashes of lattice point `k` wrapped every `period` points.
fn ooze_hash(k: vec3<i32>, period: vec3<i32>) -> vec4<f32> {
    let w = vec3<u32>(((k % period) + period) % period);
    var h = w.x * 1664525u + w.y * 1013904223u + w.z * 2654435761u + 0x9E3779B9u;
    h = (h ^ (h >> 16u)) * 0x7FEB352Du;
    h = (h ^ (h >> 15u)) * 0x846CA68Bu;
    let a = h ^ (h >> 16u);
    let b = a * 0x27D4EB2Du;
    return vec4<f32>(vec4<u32>(a, b, b ^ (a >> 7u), a ^ (b << 3u)) & vec4<u32>(0xFFFFu)) / 65535.0;
}

// Smooth value noise at `p`, its lattice `size` metres across in xy and `time` seconds in z.
fn ooze_noise(p: vec2<f32>, size: f32, time: f32) -> f32 {
    let q = vec3<f32>(p / size, frame.shore.z / time);
    let period = vec3<i32>(i32(round(192.0 / size)), i32(round(192.0 / size)), i32(round(600.0 / time)));
    let i = vec3<i32>(floor(q));
    let f = fract(q);
    let u = f * f * (3.0 - 2.0 * f);
    var z = array<f32, 2>(0.0, 0.0);
    for (var c = 0; c < 2; c++) {
        let a = ooze_hash(i + vec3<i32>(0, 0, c), period).x;
        let b = ooze_hash(i + vec3<i32>(1, 0, c), period).x;
        let d = ooze_hash(i + vec3<i32>(0, 1, c), period).x;
        let e = ooze_hash(i + vec3<i32>(1, 1, c), period).x;
        z[c] = mix(mix(a, b, u.x), mix(d, e, u.x), u.y);
    }
    return mix(z[0], z[1], u.z);
}

// One grid's lumps at `q` (metres, bent): `cell` its spacing, `reach` the least and the most; x
// their field, y how deep a popped lump's dimple is, z the gloss of a popping lump's edge.
fn ooze_grid(q: vec2<f32>, cell: f32, reach: vec2<f32>, layer: i32) -> vec3<f32> {
    let at = vec2<i32>(floor(q / cell));
    let period = vec3<i32>(i32(round(192.0 / cell)), i32(round(192.0 / cell)), 4);
    var out = vec3<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let k = at + vec2<i32>(i, j);
            let h = ooze_hash(vec3<i32>(k, 2 * layer), period);
            let g = ooze_hash(vec3<i32>(k, 2 * layer + 1), period);
            // Lives of 3, 4, 5 or 6 seconds.
            let life = 3.0 + floor(h.z * 3.999);
            let t = fract(frame.shore.z / life + h.x);
            let a = 6.2831853 * g.w;
            let centre = (vec2<f32>(k) + 0.25 + 0.5 * g.xy) * cell + vec2<f32>(cos(a), sin(a)) * OOZE_DRIFT * t;
            let most = mix(reach.x, reach.y, h.w);
            let d = length(q - centre);
            let x0 = min(d / most, 1.0);
            let under = (1.0 - x0 * x0) * (1.0 - x0 * x0);
            if (t < OOZE_SWELLS_FOR) {
                // Swelling up out of the ooze to its widest, rounding out as it goes.
                let s = t / OOZE_SWELLS_FOR;
                let x = min(d / (most * (0.15 + 0.85 * sqrt(s))), 1.0);
                out.x += (1.0 - x * x) * (1.0 - x * x) * (0.5 + 0.6 * smoothstep(0.0, 0.3, s) + 0.1 * s);
                // The dimple the last lump left, filling.
                out.y += under * max(1.0 - t / OOZE_FILLS_FOR, 0.0);
            } else {
                // Popping: it recedes at once, its edge flashing as it goes, and leaves a dimple.
                let s = (t - OOZE_SWELLS_FOR) / (1.0 - OOZE_SWELLS_FOR);
                let r = most * (1.0 - s);
                let x = min(d / max(r, 1e-4), 1.0);
                out.x += (1.0 - x * x) * (1.0 - x * x) * 1.2 * (1.0 - s);
                out.y += under * s;
                out.z += exp(-squared((d - 0.55 * r) / (0.03 + 0.05 * s))) * (1.0 - s * s);
            }
        }
    }
    return out;
}

// The lumps at `p` (metres): x their field (a lump's edge at 0.5, its top past 1), y how deep the
// dimples popped lumps leave are, z the gloss of a popping lump's edge.
fn ooze_lumps(p: vec2<f32>) -> vec3<f32> {
    let bend = vec2<f32>(ooze_noise(p, OOZE_BEND.x, OOZE_BEND.y), ooze_noise(p + 0.5 * OOZE_BEND.x, OOZE_BEND.x, OOZE_BEND.y));
    let wobble = vec2<f32>(ooze_noise(p, OOZE_WOBBLE.x, OOZE_WOBBLE.y), ooze_noise(p + 0.5 * OOZE_WOBBLE.x, OOZE_WOBBLE.x, OOZE_WOBBLE.y));
    let q = p + (bend - 0.5) * 2.0 * OOZE_BEND.z + (wobble - 0.5) * 2.0 * OOZE_WOBBLE.z;
    return ooze_grid(q, OOZE_CELL.x, OOZE_REACH.xy, 0) + ooze_grid(q, OOZE_CELL.y, OOZE_REACH.zw, 1);
}

// Retail's acid at `p` (metres), its picture `slot` read as `c` there, under normal `n`, with
// `wdx`/`wdy` the pixel's steps across the world: its colour, its normal and its roughness.
struct Ooze {
    c: vec3<f32>,
    n: vec3<f32>,
    rough: f32,
}

fn ooze(c: vec3<f32>, slot: u32, n: vec3<f32>, p: vec2<f32>, wdx: vec3<f32>, wdy: vec3<f32>) -> Ooze {
    var o: Ooze;
    o.c = c;
    o.n = n;
    o.rough = KIND_ROUGHNESS[KIND_OOZE];
    let near = 1.0 - smoothstep(OOZE_FAR.x, OOZE_FAR.y, max(length(wdx), length(wdy)));
    if (near <= 0.0) {
        return o;
    }
    // Another era's palette: its picture's mean over end of retail's.
    let mean = textureSampleLevel(textures[slot], samp_repeat, vec2<f32>(0.5), 16.0).rgb;
    let tint = clamp(mean / OOZE_MEAN, vec3<f32>(0.5), vec3<f32>(2.0));
    let e = 0.03;
    let f = ooze_lumps(p);
    let fx = ooze_lumps(p + vec2<f32>(e, 0.0)).x;
    let fy = ooze_lumps(p + vec2<f32>(0.0, e)).x;
    let grad = vec2<f32>(fx - f.x, fy - f.x) / e;
    let lump = smoothstep(0.44, 0.52, f.x);
    let dome = clamp((f.x - 0.48) / 0.7, 0.0, 1.0);
    let width = max(length(wdx), length(wdy));
    let fine = 1.0 - smoothstep(0.01, 0.04, width);
    let grain = mix(0.5, ooze_noise(p, OOZE_GRAIN.x, 600.0) * 0.6 + ooze_noise(p, OOZE_GRAIN.x * 0.5, 600.0) * 0.4, fine);
    // The valleys: mottled deep green, darkest at a lump's foot and in a fresh dimple, with pale
    // gloss winding along the lumps' outlines a little way out, broken here and there.
    var valley = mix(OOZE_DEEP * 0.55, OOZE_VALLEY * 0.85, smoothstep(0.3, 0.8, grain));
    valley = mix(valley, OOZE_DEEP * 0.7, smoothstep(0.22, 0.44, f.x) * 0.7 + min(f.y, 1.0));
    let broken = smoothstep(0.35, 0.6, ooze_noise(p, 0.48, 8.0));
    let lines = exp(-squared((f.x - 0.3) / 0.022)) * broken;
    valley = mix(valley, OOZE_GLOSS * 0.55, min(lines, 1.0) * 0.8);
    // The lumps: their edge, their body, their top, mottled, their side away from the light darker.
    let slope = length(grad);
    let toward = dot(-grad / max(slope, 1e-4), OOZE_LIT);
    let steep = smoothstep(0.6, 3.0, slope);
    var body = mix(OOZE_EDGE, OOZE_BODY, smoothstep(0.0, 0.15, dome));
    body = mix(body, OOZE_TOP, smoothstep(0.4, 1.0, dome) * 0.55);
    // Creases where lumps run into each other.
    body = mix(body, OOZE_EDGE * 0.7, exp(-squared((f.x - 0.75) / 0.03)) * max(-toward, 0.0) * 0.6);
    body = mix(body, OOZE_EDGE * 0.8, max(-toward, 0.0) * steep * 0.7);
    body *= mix(0.85, 1.1, grain);
    // Gloss on the rim toward the light and along a line over each lump's shoulder: thin pale
    // streaks, as retail's picture paints them.
    let rim = smoothstep(0.45, 0.9, toward) * steep * exp(-squared((f.x - 0.6) / 0.07));
    let shoulder = smoothstep(0.2, 0.8, toward) * exp(-squared((f.x - 0.87) / 0.035)) * broken;
    let spot = smoothstep(0.85, 1.0, dome) * smoothstep(0.62, 0.8, ooze_noise(p, 0.24, 6.0));
    var lit = mix(valley, body, lump);
    lit = mix(lit, OOZE_GLOSS, clamp(rim + shoulder * 0.8 + spot * 0.6, 0.0, 1.0));
    // A popping lump's edge flashes as it recedes.
    lit = mix(lit, OOZE_GLOSS * 1.2, clamp(f.z, 0.0, 1.0) * 0.85);
    o.c = mix(c, lit * tint, near);
    o.n = normalize(n + vec3<f32>(-grad * 0.12 * near, 0.0) * step(0.5, n.z));
    o.rough = mix(0.28, 0.1, lump);
    return o;
}

// Retail's lava sheets drawn live (`KIND_LAVA`): a crust of dark rounded plates over molten rock,
// made here in the world's own metres with no picture, so sheets meet with no seam. The crust
// creeps across the world over the day and its plates wander in their cells; each seam opens and
// closes slowly, hottest where it is widest and where three plates part, and a plate now and then
// thins to a dull red and crusts over again. The creep is whole blocks a day (the clock's 86,400 s
// wrap, `frame.sun_light.w`); every other period divides ten minutes (`frame.shore.z`) and every
// size a block (192 m).
// The plates' spacing, metres (retail's picture's, about seven to its five metres); how far a
// plate's heart wanders in its cell, a share of it, and the seconds a wander takes.
const LAVA_CELL: f32 = 0.75;
// How long the plates are over their width, and the way they lie (the bends turn it about).
const LAVA_LONG: f32 = 1.35;
const LAVA_ALONG = vec2<f32>(0.866, 0.5);
const LAVA_WANDER = vec2<f32>(0.2, 30.0);
// How many blocks the crust creeps east and north a day: about four centimetres a second.
const LAVA_CREEP = vec2<f32>(16.0, 9.0);
// The slow bend of the plates' outlines: metres across, seconds to change, how far it bends.
const LAVA_BEND = vec3<f32>(2.4, 75.0, 0.42);
// The finer bend that rounds the plates' outlines: metres across, seconds, how far.
const LAVA_CURL = vec3<f32>(0.64, 40.0, 0.11);
// How round the plates' corners are, plates.
const LAVA_ROUND: f32 = 0.09;
// A seam's half width, metres, shut and open; how far its warm rim reaches past it.
const LAVA_SEAM = vec3<f32>(0.012, 0.048, 0.05);
// How wide the glow where three plates part spreads, metres.
const LAVA_JOIN: f32 = 0.1;
// The crust's colours, linear, from retail's picture's plates: their darkest, their body, their
// highest; and its fine grain, metres across.
const LAVA_DEEP = vec3<f32>(0.004, 0.0018, 0.0015);
const LAVA_BODY = vec3<f32>(0.011, 0.0035, 0.0045);
const LAVA_TOP = vec3<f32>(0.028, 0.012, 0.009);
const LAVA_GRAIN: f32 = 0.16;
// A plate's dome: how far in from its seam it rises, metres, how steep its foot is, and how much
// darker its foot is than its crown.
const LAVA_DOME = vec3<f32>(0.3, 0.55, 0.4);
// The crust hardening to stone as it cools: its pits' sizes, metres, how far they bend the light,
// and how far from a seam it is stone.
const LAVA_STONE = vec4<f32>(0.04, 0.012, 0.02, 0.22);
// The molten rock's colours, linear, from retail's picture's seams: its dull red, red, orange and
// yellow, which `molten_heat` reads as the picture's.
const LAVA_DULL = vec3<f32>(0.12, 0.006, 0.003);
const LAVA_RED = vec3<f32>(0.3, 0.005, 0.002);
const LAVA_ORANGE = vec3<f32>(0.54, 0.17, 0.0);
const LAVA_YELLOW = vec3<f32>(0.6, 0.5, 0.02);
// The pixel's width, metres, over which the plates give way to the picture's mean far off.
const LAVA_FAR = vec2<f32>(0.25, 0.8);
const LAVA_MEAN = vec3<f32>(0.124, 0.02, 0.0036);
// How a seam's opening beats: its periods, seconds (each, and twice each, divides ten minutes).
const LAVA_BEATS = array<f32, 6>(12.0, 15.0, 20.0, 25.0, 30.0, 30.0);

// Where plate `k`'s heart is now, in plates.
fn lava_heart(k: vec2<i32>) -> vec2<f32> {
    let h = ooze_hash(vec3<i32>(k, 5), vec3<i32>(240, 240, 8));
    let a = 6.2831853 * (frame.shore.z / LAVA_WANDER.y + h.z);
    let w = LAVA_WANDER.x;
    return vec2<f32>(k) + 0.5 + (h.xy - 0.5) * (1.0 - 2.0 * w) + vec2<f32>(cos(a), sin(a)) * 0.5 * w;
}

// How open plate `k`'s seams are now, 0 to 1, on a beat of its own.
fn lava_open(k: vec2<i32>) -> f32 {
    let h = ooze_hash(vec3<i32>(k, 6), vec3<i32>(240, 240, 8));
    let beat = LAVA_BEATS[min(u32(h.x * 6.0), 5u)];
    let s = 0.5 + 0.5 * sin(6.2831853 * (frame.shore.z / beat + h.y));
    return s * s * (3.0 - 2.0 * s);
}

// How thin plate `k`'s crust is now: mostly nought, now and then rising to 1 and crusting over.
fn lava_thin(k: vec2<i32>) -> f32 {
    let h = ooze_hash(vec3<i32>(k, 7), vec3<i32>(240, 240, 8));
    let beat = LAVA_BEATS[min(u32(h.x * 6.0), 5u)] * 2.0;
    let s = 0.5 + 0.5 * sin(6.2831853 * (frame.shore.z / beat + h.y));
    return smoothstep(0.85, 1.0, s) * step(0.8, h.w);
}

// The plates at `q` (in plates): x how far the nearest seam is and y the next nearest (plates),
// zw the way to the nearest seam; and which plates it parts.
struct LavaPlates {
    near: vec4<f32>,
    plate: vec2<i32>,
    other: vec2<i32>,
}

fn lava_plates(q: vec2<f32>) -> LavaPlates {
    let base = vec2<i32>(floor(q));
    var best = 1e9;
    var bk = base;
    var bo = vec2<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let k = base + vec2<i32>(i, j);
            let o = lava_heart(k) - q;
            let d = dot(o, o);
            if (d < best) {
                best = d;
                bk = k;
                bo = o;
            }
        }
    }
    var r: LavaPlates;
    r.near = vec4<f32>(9.0, 9.0, 1.0, 0.0);
    r.plate = bk;
    r.other = bk;
    for (var j = -2; j <= 2; j++) {
        for (var i = -2; i <= 2; i++) {
            let k = bk + vec2<i32>(i, j);
            if (i == 0 && j == 0) {
                continue;
            }
            let o = lava_heart(k) - q;
            let dv = o - bo;
            let len = length(dv);
            if (len < 1e-4) {
                continue;
            }
            let way = dv / len;
            let e = dot(0.5 * (bo + o), way);
            if (e < r.near.x) {
                r.near.y = r.near.x;
                r.near.x = e;
                r.near = vec4<f32>(r.near.xy, way);
                r.other = k;
            } else if (e < r.near.y) {
                r.near.y = e;
            }
        }
    }
    // The two nearest seams met softly, so a plate's corners round off.
    let a = exp(-r.near.x / LAVA_ROUND);
    let b = exp(-r.near.y / LAVA_ROUND);
    r.near.x = max(-LAVA_ROUND * log(max(a + b, 1e-20)), 0.0);
    return r;
}

// Retail's lava at `p` (metres) under normal `n`, with `wdx`/`wdy` the pixel's steps across the
// world: its colour as retail's picture paints it (which `molten_heat` reads for its glow), its
// normal and its roughness.
struct Lava {
    c: vec3<f32>,
    n: vec3<f32>,
    rough: f32,
}

// Molten rock `t` hot (0 to 1) over crust `crust`, `share` of it molten.
fn lava_colour(crust: vec3<f32>, t: f32, share: f32) -> vec3<f32> {
    var m = mix(LAVA_DULL, LAVA_RED, smoothstep(0.0, 0.35, t));
    m = mix(m, LAVA_ORANGE, smoothstep(0.35, 0.7, t));
    m = mix(m, LAVA_YELLOW, smoothstep(0.7, 1.0, t));
    return mix(crust, m, clamp(share, 0.0, 1.0));
}

fn lava(p: vec2<f32>, n: vec3<f32>, wdx: vec3<f32>, wdy: vec3<f32>) -> Lava {
    var o: Lava;
    o.n = n;
    o.rough = KIND_ROUGHNESS[KIND_LAVA];
    o.c = LAVA_MEAN;
    // The pixel's width across the surface, by its area: a glancing view's long footprint would
    // blur the seams' width along it into a flood.
    let width = sqrt(length(wdx) * length(wdy));
    let near = 1.0 - smoothstep(LAVA_FAR.x, LAVA_FAR.y, width);
    if (near <= 0.0) {
        return o;
    }
    // The crust crept so far today, whole blocks at the wrap.
    let crept = p - fract(LAVA_CREEP * (frame.sun_light.w / 86400.0)) * 192.0;
    let bend = vec2<f32>(ooze_noise(crept, LAVA_BEND.x, LAVA_BEND.y),
                         ooze_noise(crept + 0.5 * LAVA_BEND.x, LAVA_BEND.x, LAVA_BEND.y));
    let curl = vec2<f32>(ooze_noise(crept, LAVA_CURL.x, LAVA_CURL.y),
                         ooze_noise(crept + 0.5 * LAVA_CURL.x, LAVA_CURL.x, LAVA_CURL.y));
    let at = crept + (bend - 0.5) * 2.0 * LAVA_BEND.z + (curl - 0.5) * 2.0 * LAVA_CURL.z;
    // Stretched along the way the plates lie, so they come out long, as retail's are.
    let across = vec2<f32>(-LAVA_ALONG.y, LAVA_ALONG.x);
    let sq = (LAVA_ALONG * dot(at, LAVA_ALONG) / LAVA_LONG + across * dot(at, across)) / LAVA_CELL;
    let r = lava_plates(sq);
    let d = r.near.x * LAVA_CELL;
    let d2 = r.near.y * LAVA_CELL;
    let open = sqrt(lava_open(r.plate) * lava_open(r.other));
    let half = mix(LAVA_SEAM.x, LAVA_SEAM.y, open);
    // The seam: molten across, hottest down its middle, its edge blurred over the pixel; its rim
    // warms the crust's edge.
    let aa = width * 0.75;
    let core = 1.0 - smoothstep(max(half - aa, 0.0) * 0.4, half + aa, d);
    let rim = 1.0 - smoothstep(half, half + LAVA_SEAM.z + aa, d);
    let join = exp(-(d * d + d2 * d2) / (LAVA_JOIN * LAVA_JOIN));
    var molten = max(smoothstep(0.0, 0.4, core), 0.6 * rim);
    var hot = mix(0.15, mix(0.4, 0.85, open), core);
    molten = max(molten, join);
    hot = max(hot, join * mix(0.8, 1.0, open));
    // A plate thinning to a dull red, cooler toward its middle, and the faint veins in the crust.
    let inner = smoothstep(half, half + 0.25, d);
    let thin = lava_thin(r.plate) * (1.0 - 0.5 * inner);
    let fine = 1.0 - smoothstep(0.012, 0.03, width);
    let vein = exp(-squared((ooze_noise(at, 0.32, 600.0) - 0.5) / 0.02)) * inner * fine;
    let mottle = ooze_noise(at, 0.2, 30.0);
    let plate = max(thin * smoothstep(0.3, 0.8, mottle) * 0.6, vein * 0.3);
    hot = select(hot, max(hot, 0.1 + 0.2 * thin), plate > molten);
    molten = max(molten, plate);
    // The crust: dark, mottled, its plates rounded, darkest down their sides toward a seam.
    let grain = mix(0.5, ooze_noise(at, LAVA_GRAIN, 600.0) * 0.6 + ooze_noise(at, LAVA_GRAIN * 0.5, 600.0) * 0.4, fine);
    let top = smoothstep(half, half + 0.3, d);
    var crust = mix(LAVA_DEEP, mix(LAVA_BODY, LAVA_TOP, smoothstep(0.35, 0.8, grain)), top);
    crust *= mix(0.8, 1.2, grain);
    o.c = mix(LAVA_MEAN, lava_colour(crust, hot, molten), near);
    // Away from the seams the crust has cooled to rough, pitted stone, grained light and dark.
    let hard = smoothstep(half, half + LAVA_STONE.w, d) * (1.0 - smoothstep(0.01, 0.05, width)) * near;
    var pits = vec2<f32>(0.0);
    if (hard > 0.0) {
        let e = 0.012;
        let s0 = ooze_noise(at, LAVA_STONE.x, 600.0) + 0.5 * ooze_noise(at, LAVA_STONE.y, 600.0);
        let sx = ooze_noise(at + vec2<f32>(e, 0.0), LAVA_STONE.x, 600.0) + 0.5 * ooze_noise(at + vec2<f32>(e, 0.0), LAVA_STONE.y, 600.0);
        let sy = ooze_noise(at + vec2<f32>(0.0, e), LAVA_STONE.x, 600.0) + 0.5 * ooze_noise(at + vec2<f32>(0.0, e), LAVA_STONE.y, 600.0);
        pits = vec2<f32>(sx - s0, sy - s0) / e * LAVA_STONE.z * hard;
        // Grained dark and light, and each pit's face toward the seam lit by its glow.
        let grained = 0.4 + 1.1 * smoothstep(0.35, 1.15, s0);
        let toward = 1.0 + clamp(-dot(pits, r.near.zw) * 4.0, -0.5, 0.9);
        o.c *= mix(1.0, grained * toward, hard * (1.0 - molten));
    }
    // A plate's dome leans toward the seam it falls to, steepest at its foot, its foot darker.
    let rise = clamp((d - half) / LAVA_DOME.x, 0.0, 1.0);
    let lean = (1.0 - rise) * LAVA_DOME.y * (1.0 - core) * near;
    o.c *= mix(1.0, mix(1.0 - LAVA_DOME.z, 1.1, sqrt(rise)), (1.0 - molten) * near);
    o.n = normalize(n + vec3<f32>(r.near.zw * lean - pits, 0.0) * step(0.5, n.z));
    o.rough = mix(mix(0.75, 0.45, molten), 0.95, hard);
    return o;
}

// The volcano ground's flares (`lava.rs`, whose sites and beats these are): how far the nearest
// flaring site brightens the cracks at `p` (render space, metres), 0 to 1.
const FLARE_CELL: f32 = 12.0;
const FLARE_REACH: f32 = 7.0;
const FLARE_BEATS = array<f32, 6>(40.0, 50.0, 60.0, 75.0, 100.0, 120.0);
const FLARE_FROM: f32 = 0.7;
const FLARE_SHARE: f32 = 0.6;
// The cracks' slow pulse: its patches, metres, its seconds, and how far it dims and brightens them.
const CRACK_PULSE = vec3<f32>(6.0, 30.0, 0.25);
// The surges under the volcano ground, when its cracks brighten toward yellow and widen, rolling
// in from far off to the eye: the slots they come in, one to a slot, seconds (each divides the
// clock's ten-minute wrap), and the most one comes after its slot starts, so they come a minute
// apart at least; how far off it starts, metres, how long it takes to reach the eye, and the share
// of its strength it starts with, growing to the whole by two thirds of its way; how long a crack
// takes to rise, when it starts to fade and when it is gone; how strong a surge is at
// most, its patches, metres, and the least share of that a patch takes; and how far it widens the
// cracks and brightens them.
const CRACK_SURGE_SLOT = vec2<f32>(75.0, 15.0);
const CRACK_SURGE_ROLL = vec3<f32>(80.0, 1.07, 0.15);
const CRACK_SURGE_LIFE = vec3<f32>(0.4, 0.6, 4.6);
const CRACK_SURGE_STRENGTH = vec3<f32>(0.65, 12.0, 0.7);
// The gentle swells between surges, rolling in as they do: their slots, one to a slot, seconds
// (dividing the wrap), the shortest and longest a swell lasts, and how strong one is.
const CRACK_SWELL = vec4<f32>(6.0, 3.0, 5.0, 0.15);
const CRACK_SURGE_WIDEN: f32 = 0.75;
const CRACK_SURGE_LIFT: f32 = 0.6;
// How molten a texel is for it to take a surge's colour whole.
const CRACK_OWN: f32 = 0.3;
// How much hotter and brighter a flare makes the cracks.
const FLARE_HEAT = vec2<f32>(0.4, 0.8);

fn volcano_flare(p: vec2<f32>) -> f32 {
    let base = vec2<i32>(floor(p / FLARE_CELL));
    let period = vec3<i32>(16, 16, 8);
    var most = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let k = base + vec2<i32>(i, j);
            let h = ooze_hash(vec3<i32>(k, 3), period);
            if (h.w >= FLARE_SHARE) {
                continue;
            }
            let at = (vec2<f32>(k) + 0.25 + 0.5 * h.xy) * FLARE_CELL;
            let beat = FLARE_BEATS[min(u32(h.z * 6.0), 5u)];
            let phase = ooze_hash(vec3<i32>(k, 4), period).x;
            let s = 0.5 + 0.5 * sin(6.2831853 * (frame.shore.z / beat + phase));
            let f = smoothstep(FLARE_FROM, 1.0, s);
            most = max(most, f * (1.0 - smoothstep(0.0, FLARE_REACH, distance(p, at))));
        }
    }
    return most;
}

// How far a surge or a swell has the volcano ground's cracks at `p` (render space, metres)
// brightened now, 0 to 1: rolling in from far off to the eye, stronger in some patches than others.
fn crack_surge(p: vec3<f32>) -> f32 {
    let way = 1.0 - clamp(distance(p, frame.camera.xyz) / CRACK_SURGE_ROLL.x, 0.0, 1.0);
    let t = frame.shore.z - CRACK_SURGE_ROLL.y * way;
    let slots = i32(round(600.0 / CRACK_SURGE_SLOT.x));
    let slot = floor(t / CRACK_SURGE_SLOT.x);
    let h = ooze_hash(vec3<i32>(0, 0, (i32(slot) % slots + slots) % slots), vec3<i32>(1, 1, slots));
    let u = t - slot * CRACK_SURGE_SLOT.x - CRACK_SURGE_SLOT.y * h.y;
    let surge = mix(CRACK_SURGE_ROLL.z, 1.0, smoothstep(0.0, 0.67, way)) * smoothstep(0.0, CRACK_SURGE_LIFE.x, u)
        * (1.0 - smoothstep(CRACK_SURGE_LIFE.y, CRACK_SURGE_LIFE.z, u));
    let swells = i32(round(600.0 / CRACK_SWELL.x));
    let at = floor(t / CRACK_SWELL.x);
    let g = ooze_hash(vec3<i32>(1, 0, (i32(at) % swells + swells) % swells), vec3<i32>(2, 1, swells));
    let long = mix(CRACK_SWELL.y, CRACK_SWELL.z, g.x);
    let v = clamp((t - at * CRACK_SWELL.x) / long, 0.0, 1.0);
    let swell = CRACK_SWELL.w * (0.5 - 0.5 * cos(6.2831853 * v));
    let share = mix(CRACK_SURGE_STRENGTH.z, 1.0, ooze_noise(p.xy, CRACK_SURGE_STRENGTH.y, 600.0));
    return share * max(CRACK_SURGE_STRENGTH.x * surge, swell);
}

// `c` turned `a` radians round the hues, its brightness kept (a turn in YIQ).
fn hue_turn(c: vec3<f32>, a: f32) -> vec3<f32> {
    let y = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let i = dot(c, vec3<f32>(0.596, -0.274, -0.322));
    let q = dot(c, vec3<f32>(0.211, -0.523, 0.312));
    let cs = cos(a);
    let sn = sin(a);
    let i2 = i * cs - q * sn;
    let q2 = i * sn + q * cs;
    return max(vec3<f32>(y + 0.956 * i2 + 0.621 * q2, y - 0.272 * i2 - 0.647 * q2, y - 1.106 * i2 + 1.703 * q2), vec3<f32>(0.0));
}

// Polished metal's sheen at normal `n` seen along `v`: the bright band where its mirror meets the
// horizon, dimmer by night and indoors, and a broad glint of the sun by day outdoors, in its own
// colour.
fn polish_sheen(n: vec3<f32>, v: vec3<f32>, indoor: bool) -> f32 {
    let r = reflect(-v, n);
    let band = exp(-squared((r.z - POLISH_HORIZON) / POLISH_BAND_WIDTH));
    let glint = pow(max(dot(r, frame.sun_dir.xyz), 0.0), POLISH_GLINT_POWER);
    let day = select(0.3 + 0.7 * clamp(frame.sun_dir.z * 3.0, 0.0, 1.0), POLISH_INDOOR, indoor);
    let sun = select(frame.sun_dir.w, 0.0, indoor);
    return (POLISH_BAND * band + POLISH_GLINT * glint * sun) * day;
}

// Polished metal: where its horizon band lies, how wide it is and how bright; how tight the sun's
// glint is and how bright; how much of it shows indoors.
const POLISH_HORIZON: f32 = 0.05;
const POLISH_BAND_WIDTH: f32 = 0.16;
const POLISH_BAND: f32 = 1.8;
const POLISH_GLINT_POWER: f32 = 10.0;
const POLISH_GLINT: f32 = 3.0;
const POLISH_INDOOR: f32 = 0.4;

// An alpha map's walk at `r` quarter turns, as the texture merge walks it.
fn rotate_uv(uv: vec2<f32>, r: u32) -> vec2<f32> {
    switch r {
        case 1u: { return vec2<f32>(1.0 - uv.y, uv.x); }
        case 2u: { return vec2<f32>(1.0 - uv.x, 1.0 - uv.y); }
        case 3u: { return vec2<f32>(uv.y, 1.0 - uv.x); }
        default: { return uv; }
    }
}

fn rotate_d(d: vec2<f32>, r: u32) -> vec2<f32> {
    switch r {
        case 1u: { return vec2<f32>(-d.y, d.x); }
        case 2u: { return -d; }
        case 3u: { return vec2<f32>(d.y, -d.x); }
        default: { return d; }
    }
}

// Whether `p` lies inside a room volume over this terrain cell: the ground there is cut away.
fn inside_a_room(cell: TerrainCell, p: vec3<f32>) -> bool {
    for (var k = 0u; k < cell.cut_count; k++) {
        let at = cut_lists[cell.cut_first + k];
        let lo = cuts[at];
        let hi = cuts[at + 1u];
        if (any(p < lo.xyz - 0.02) || any(p > hi.xyz + 0.02)) {
            continue;
        }
        // Past its building's reach at the most Object Detail the room is not drawn: the ground
        // stays.
        if (distance(p, frame.camera.xyz) * bitcast<f32>(frame.switches.z) >= hi.w) {
            continue;
        }
        var inside = true;
        let n = bitcast<u32>(lo.w);
        for (var q = 0u; q < n; q++) {
            let pl = cuts[at + 2u + q];
            if (dot(pl.xyz, p) + pl.w < -0.02) {
                inside = false;
                break;
            }
        }
        if (inside) {
            return true;
        }
    }
    return false;
}

@fragment
fn fs_depth(in: DepthOut) {
    if (frame.switches.y != 0u && inside_a_room(cells[in.extra], in.world)) {
        discard;
    }
}

// The ground's surface, each part where the frame asks for it: layers blended by
// their heights, steep ground's pictures projected along the slope, fine bends near the eye, and
// a tint and a second, turned placement of the pictures across large areas.

// Steep ground takes its pictures stood up along the slope from this up-facing (the normal's
// height) and wholly by the next (`renderer::TRIPLANAR`).
const TRIPLANAR_FROM: f32 = 0.8;
const TRIPLANAR_WHOLE: f32 = 0.6;
// How far a layer's height carries it past its plain share, and how much sharper it makes the
// edge per unit of height between the two.
const HEIGHT_REACH: f32 = 0.6;
// How much of the mud picture's grain the bed's silt takes, and how much wider than a pixel its
// blur reads.
const BED_GRAIN: f32 = 0.8;
const BED_BLUR: f32 = 32.0;
// Steep ground under retail's water picture: its colour without the rock picture, and its
// roughness.
const CLIFF_ROCK: vec3<f32> = vec3<f32>(0.28, 0.26, 0.22);
const CLIFF_ROUGH: f32 = 0.9;
const HEIGHT_SHARPEN: f32 = 3.0;
// The second placement's patches and the tint's two scales, metres.
const MACRO_PATCH: f32 = 31.0;
const MACRO_TINT: vec2<f32> = vec2<f32>(57.0, 197.0);
// The second placement's turn (cosine, sine) and shift.
const MACRO_TURN: vec2<f32> = vec2<f32>(0.6, 0.8);
const MACRO_SHIFT: vec2<f32> = vec2<f32>(0.31, 0.57);
// How strongly the close detail bends the ground, per surface kind (`SurfaceKind::ALL`'s order).
const DETAIL_BEND = array<f32, 11>(0.5, 0.8, 0.5, 0.2, 0.3, 0.6, 0.4, 0.0, 0.25, 0.8, 0.15);

// Layer `l`'s close detail: none on wind-rippled sand (yellow, grey), whose ripples are its relief.
fn detail_of(l: vec4<u32>, kind: u32) -> f32 {
    let t = (l.z >> 16u) & 0xFFu;
    return select(DETAIL_BEND[kind], 0.0, t == 10u || t == 11u);
}

// One ground picture's colour, roughness, bend (its normal's east and north parts), height
// (`has` 1 where the picture has one) and, molten, its heat (`molten_heat`).
struct GroundSample {
    colour: vec3<f32>,
    rough: f32,
    bend: vec2<f32>,
    height: f32,
    has: f32,
    heat: vec2<f32>,
}

// How the pictures are laid at a pixel: the world point and its changes across the pixel, the
// share taken along the slope (`side`) and of it the share stood on the plane facing east
// (`east`), and the share of the second, turned placement (`turn`).
struct Lay {
    p: vec3<f32>,
    wdx: vec3<f32>,
    wdy: vec3<f32>,
    side: f32,
    east: f32,
    turn: f32,
}

fn turned(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(MACRO_TURN.x * v.x - MACRO_TURN.y * v.y, MACRO_TURN.y * v.x + MACRO_TURN.x * v.y);
}

fn unturned(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(MACRO_TURN.x * v.x + MACRO_TURN.y * v.y, -MACRO_TURN.y * v.x + MACRO_TURN.x * v.y);
}

// Where render space's origin falls in a picture laid along the world's axes `s` times a metre
// (each axis its own), the whole repeats left out: kept exact, the origin being whole blocks.
fn origin_uv(k: vec2<f32>, s: vec2<f32>) -> vec2<f32> {
    return fract(k * fract(192.0 * s));
}

// [`origin_uv`] for the second, turned placement of a picture laid flat `s` times a metre.
fn origin_turned(s: vec2<f32>) -> vec2<f32> {
    let k = vec2<f32>(origin_block());
    let ex = turned(vec2<f32>(s.x, 0.0));
    let ny = turned(vec2<f32>(0.0, s.y));
    return fract(k.x * fract(192.0 * ex) + k.y * fract(192.0 * ny));
}

// A picture at `uv` (render space's, with the origin's share `o` and, for the second placement,
// `ot`), the second placement mixed in by `turn`.
fn placed(slot: u32, uv: vec2<f32>, o: vec2<f32>, ot: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, turn: f32) -> vec4<f32> {
    let gx = dx * mip_scale();
    let gy = dy * mip_scale();
    var c = vec4<f32>(0.0);
    if (turn < 1.0) {
        c = textureSampleGrad(textures[slot], samp_repeat, uv + o, gx, gy) * (1.0 - turn);
    }
    if (turn > 0.0) {
        c += textureSampleGrad(textures[slot], samp_repeat, turned(uv) + ot + MACRO_SHIFT, turned(gx),
                               turned(gy)) * turn;
    }
    return c;
}

// A picture repeated `per_m` times a metre, laid on the world: flat (east along its width, north
// up it), and stood up on the upright planes where the ground is steep.
fn ground_read(slot: u32, per_m: f32, lay: Lay) -> vec4<f32> {
    let s = vec2<f32>(1.0, -1.0) * per_m;
    let k = vec2<f32>(origin_block());
    var c = vec4<f32>(0.0);
    if (lay.side < 1.0) {
        c = placed(slot, lay.p.xy * s, origin_uv(k, s), origin_turned(s), lay.wdx.xy * s, lay.wdy.xy * s, lay.turn) * (1.0 - lay.side);
    }
    if (lay.side > 0.0) {
        var q = vec4<f32>(0.0);
        if (lay.east < 1.0) {
            let o = vec2<f32>(origin_uv(k, s).x, 0.0);
            let ot = fract(k.x * fract(192.0 * turned(vec2<f32>(s.x, 0.0))));
            q = placed(slot, lay.p.xz * s, o, ot, lay.wdx.xz * s, lay.wdy.xz * s, lay.turn) * (1.0 - lay.east);
        }
        if (lay.east > 0.0) {
            let o = vec2<f32>(origin_uv(k.yx, s).x, 0.0);
            let ot = fract(k.y * fract(192.0 * turned(vec2<f32>(s.x, 0.0))));
            q += placed(slot, lay.p.yz * s, o, ot, lay.wdx.yz * s, lay.wdy.yz * s, lay.turn) * lay.east;
        }
        c += q * lay.side;
    }
    return c;
}

// A normal picture's east and north parts where it lies flat (none where the ground is stood up).
fn ground_bend(slot: u32, per_m: f32, lay: Lay) -> vec2<f32> {
    if (lay.side >= 1.0) {
        return vec2<f32>(0.0);
    }
    let s = vec2<f32>(1.0, -1.0) * per_m;
    let uv = lay.p.xy * s;
    let o = origin_uv(vec2<f32>(origin_block()), s);
    let dx = lay.wdx.xy * s * mip_scale();
    let dy = lay.wdy.xy * s * mip_scale();
    var b = vec2<f32>(0.0);
    if (lay.turn < 1.0) {
        b = (textureSampleGrad(textures[slot], samp_repeat, uv + o, dx, dy).rg * 2.0 - 1.0) * (1.0 - lay.turn);
    }
    if (lay.turn > 0.0) {
        let t = textureSampleGrad(textures[slot], samp_repeat, turned(uv) + origin_turned(s) + MACRO_SHIFT,
                                  turned(dx), turned(dy)).rg * 2.0 - 1.0;
        b += unturned(t) * lay.turn;
    }
    return b * (1.0 - lay.side);
}

// One picture with its companions: its pack normal and surface (roughness, occlusion and perhaps
// height), and where its height is kept.
fn ground_picture(slot: u32, per_m: f32, lay: Lay, rough: f32, molten: bool) -> GroundSample {
    var g: GroundSample;
    let c = ground_read(slot, per_m, lay);
    g.colour = c.rgb;
    g.rough = rough;
    g.bend = vec2<f32>(0.0);
    g.height = 0.5;
    g.has = 0.0;
    g.heat = vec2<f32>(0.0);
    if (molten) {
        g.heat = molten_heat(c.rgb);
    }
    let comp = companions[slot];
    // With depth mapping off the bend is never drawn.
    if (comp.maps.x != NO_TEXTURE && frame.relief.y > 0.0) {
        g.bend = ground_bend(comp.maps.x, per_m, lay);
    }
    if (comp.maps.y != NO_TEXTURE) {
        let sf = ground_read(comp.maps.y, per_m, lay);
        g.rough = sf.r;
        // A crack's floor is shut in, but its glow is not.
        g.colour *= mix(sf.g, 1.0, g.heat.x);
        if ((comp.more.x & H_IN_SURFACE) != 0u) {
            g.height = sf.b;
            g.has = 1.0;
        }
    }
    if ((comp.more.x & H_IN_ALPHA) != 0u) {
        g.height = c.a;
        g.has = 1.0;
    }
    g.colour *= ground_detail(comp.more, lay);
    return g;
}

// A pack ground's detail grain near the eye: twice its gray in display values, so mid-gray leaves
// the colour as it is, scaled by its strength and gone by DETAIL_REACH metres.
const DETAIL_REACH: vec2<f32> = vec2<f32>(15.0, 40.0);
fn ground_detail(more: vec4<u32>, lay: Lay) -> f32 {
    let size = bitcast<f32>(more.z);
    if (size <= 0.0) {
        return 1.0;
    }
    let near = 1.0 - smoothstep(DETAIL_REACH.x, DETAIL_REACH.y, distance(lay.p, frame.camera.xyz));
    if (near <= 0.0) {
        return 1.0;
    }
    let gray = ground_read(more.y, 1.0 / size, lay).r;
    let display = max(mix(1.0, 2.0 * gray, bitcast<f32>(more.w) * near), 0.0);
    return pow(display, 2.2);
}

// One layer's ground: a dat picture repeated `tiling` times across a cell, or (a negative tiling)
// a pack picture laid at its own metres a repeat, its steep slopes' picture where the ground is
// steep.
fn ground_layer(l: vec4<u32>, lay: Lay, up: f32) -> GroundSample {
    let tiling = bitcast<f32>(l.w);
    let kind = min((l.z >> 8u) & 0xFFu, 10u);
    let rough = KIND_ROUGHNESS[kind];
    let molten = kind == KIND_MOLTEN;
    if (tiling >= 0.0) {
        return ground_picture(l.x, tiling / 24.0, lay, rough, molten);
    }
    var g = ground_picture(l.x, -1.0 / tiling, lay, rough, molten);
    let comp = companions[l.x].maps;
    let steep = 1.0 - smoothstep(0.62, 0.78, up);
    if (comp.z != NO_TEXTURE && steep > 0.0) {
        let s = ground_picture(comp.z, 1.0 / bitcast<f32>(comp.w), lay, rough, molten);
        g.colour = mix(g.colour, s.colour, steep);
        g.rough = mix(g.rough, s.rough, steep);
        g.bend = mix(g.bend, s.bend, steep);
        g.height = mix(g.height, s.height, steep);
        g.has = max(g.has, s.has);
        g.heat = mix(g.heat, s.heat, steep);
    }
    return g;
}

// The silt the bed is drawn with over retail's water picture `water`: its colour, the water
// picture's light and dark, and the mud picture's (`frame.bed`) about its mean, with its bend.
fn bed_layer(water: GroundSample, lay: Lay) -> GroundSample {
    let silt = vec3<f32>(0.15, 0.13, 0.09) * clamp(luma(water.colour) / 0.12, 0.6, 1.5);
    let slot = bitcast<u32>(frame.bed.x);
    if (slot == 0u) {
        var g = water;
        g.colour = silt;
        g.rough = 0.85;
        return g;
    }
    var g = ground_picture(slot, frame.bed.y, lay, 0.85, false);
    // The picture's fine grain about its own blur there, so the silt keeps its brightness and
    // no broad patch of the picture shows.
    var blur = lay;
    blur.wdx *= BED_BLUR;
    blur.wdy *= BED_BLUR;
    let grain = luma(ground_read(slot, frame.bed.y, lay).rgb)
        / max(luma(ground_read(slot, frame.bed.y, blur).rgb), 1e-3);
    g.colour = silt * clamp(mix(1.0, grain, BED_GRAIN), 0.3, 2.0);
    // Its height stays the water picture's, so the shore blends and stands as before.
    g.height = water.height;
    g.has = water.has;
    return g;
}

// Steep ground drawn over retail's water picture `water`: the land's bare rock (`frame.bed.zw`),
// dry, its height the water picture's as the bed's is.
fn cliff_rock_layer(water: GroundSample, lay: Lay) -> GroundSample {
    let slot = bitcast<u32>(frame.bed.z);
    var g = water;
    if (slot == 0u) {
        g.colour = CLIFF_ROCK;
        g.rough = CLIFF_ROUGH;
    } else {
        g = ground_picture(slot, frame.bed.w, lay, CLIFF_ROUGH, false);
        g.height = water.height;
        g.has = water.has;
    }
    return g;
}

// `a` and `b` mixed by `t`.
fn mix_ground(a: GroundSample, b: GroundSample, t: f32) -> GroundSample {
    var g = a;
    g.colour = mix(a.colour, b.colour, t);
    g.rough = mix(a.rough, b.rough, t);
    g.bend = mix(a.bend, b.bend, t);
    g.height = mix(a.height, b.height, t);
    g.has = max(a.has, b.has);
    g.heat = mix(a.heat, b.heat, t);
    return g;
}

// The share an overlay of plain share `over` takes over what lies under it, by their heights:
// the higher pokes through, the edge sharper the more they differ; their plain shares where
// neither has a height.
fn height_share(over: f32, h_over: f32, h_under: f32) -> f32 {
    let dh = h_over - h_under;
    let t = over + dh * HEIGHT_REACH * 4.0 * over * (1.0 - over);
    return clamp((t - 0.5) * (1.0 + HEIGHT_SHARPEN * abs(dh)) + 0.5, 0.0, 1.0);
}

// The share of the second, turned placement at `p`: patches tens of metres across, mostly one or
// the other.
fn macro_turn(p: vec2<f32>) -> f32 {
    let n = land_noise(p, MACRO_PATCH) * 0.7 + land_noise(p + vec2<f32>(31.7, 11.3), MACRO_PATCH * 0.37) * 0.3;
    return smoothstep(0.44, 0.56, n);
}

// The large-scale tint at `p`: a little lighter or darker, warmer or cooler, over a few hundred
// metres.
fn macro_tint(p: vec2<f32>) -> vec3<f32> {
    let a = land_noise(p + vec2<f32>(91.3, 12.9), MACRO_TINT.x);
    let b = land_noise(p - vec2<f32>(7.1, 55.3), MACRO_TINT.y);
    let bright = 0.9 + 0.2 * (a * 0.6 + b * 0.4);
    let warm = (b - 0.5) * 0.12;
    return bright * vec3<f32>(1.0 + warm, 1.0, 1.0 - warm);
}

// Value noise's slope at `p` in cells of `cell` metres, per cell (one look-up of its four corners).
fn noise_slope(p: vec2<f32>, cell: f32) -> vec2<f32> {
    let o = origin_cells(cell);
    let q = p / cell + o.zw;
    let i = vec2<i32>(floor(q)) + vec2<i32>(o.xy);
    let f = q - floor(q);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = land_hash(i);
    let b = land_hash(i + vec2<i32>(1, 0));
    let c = land_hash(i + vec2<i32>(0, 1));
    let d = land_hash(i + vec2<i32>(1, 1));
    let k = a - b - c + d;
    return du * vec2<f32>(b - a + k * u.y, c - a + k * u.x);
}

// Fine bends near the eye, east and north: three octaves of noise, each left out once a pixel is
// too coarse for it.
fn detail_bend(p: vec2<f32>, foot: f32) -> vec2<f32> {
    let scales = array<f32, 3>(0.9, 0.33, 0.12);
    let amounts = array<f32, 3>(0.5, 0.3, 0.2);
    var b = vec2<f32>(0.0);
    for (var k = 0u; k < 3u; k++) {
        let c = scales[k];
        let keep = 1.0 - smoothstep(c * 0.25, c * 0.75, foot);
        if (keep > 0.0) {
            b += noise_slope(p + vec2<f32>(f32(k) * 13.1, f32(k) * 7.7), c) * amounts[k] * keep;
        }
    }
    return b;
}

// The ground's relief searches fewer steps than an object's: each reads every layer.
const GROUND_RELIEF_STEPS: i32 = 16;
const GROUND_RELIEF_WALK: i32 = 6;

// Whether layer `l`'s terrain type grows the drawn cover: its relief only bends the light, the
// plants hiding the rest.
fn covered(l: vec4<u32>) -> bool {
    let t = (l.z >> 16u) & 0xFFu;
    return t < 32u && ((bitcast<u32>(frame.relief.w) >> t) & 1u) != 0u;
}

// A layer's height at `lay` (1 the top, 0 the deepest) and 1 where its picture has one; a
// covered layer's is level.
fn layer_height(l: vec4<u32>, lay: Lay) -> vec2<f32> {
    if (covered(l)) {
        return vec2<f32>(0.5, 0.0);
    }
    let tiling = bitcast<f32>(l.w);
    let per_m = select(-1.0 / tiling, tiling / 24.0, tiling >= 0.0);
    let comp = companions[l.x];
    if ((comp.more.x & H_IN_ALPHA) != 0u) {
        return vec2<f32>(ground_read(l.x, per_m, lay).a, 1.0);
    }
    if ((comp.more.x & H_IN_SURFACE) != 0u && comp.maps.y != NO_TEXTURE) {
        return vec2<f32>(ground_read(comp.maps.y, per_m, lay).b, 1.0);
    }
    return vec2<f32>(0.5, 0.0);
}

// The ground's height at `lay`, the cell's masks read at `uv`: its layers' heights laid as
// `fs_terrain` lays their colours.
fn ground_height(cell: TerrainCell, lay: Lay, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> f32 {
    var height = 0.5;
    var has_height = 0.0;
    for (var k = 0u; k < min(cell.count, 6u); k++) {
        let l = cell.layers[k];
        let h = layer_height(l, lay);
        if (k == 0u || l.y == NO_TEXTURE) {
            height = h.x;
            has_height = h.y;
        } else if (max(h.y, has_height) > 0.0) {
            let rot = l.z & 3u;
            let a = textureSampleGrad(textures[l.y], samp_clamp, rotate_uv(uv, rot),
                                      rotate_d(dx, rot) * mip_scale(), rotate_d(dy, rot) * mip_scale()).a;
            var w = 1.0 - a;
            if (has(F_HEIGHT_BLEND) && max(h.y, has_height) > 0.0) {
                w = height_share(w, h.x, height);
            }
            height = mix(height, h.x, w);
            has_height = max(has_height, h.y);
        }
    }
    return height;
}

// Where the ground's relief moves its pictures (`shift`, metres; `uv`, the cell's masks') and
// how much of the key light reaches the point past it, as `relief` does for an object.
struct GroundRelief {
    shift: vec3<f32>,
    uv: vec2<f32>,
    lit: f32,
    lamp: f32,
}

fn ground_relief(cell: TerrainCell, in: VsOut, lay: Lay, n: vec3<f32>, dx: vec2<f32>,
                 dy: vec2<f32>) -> GroundRelief {
    var r: GroundRelief;
    r.shift = vec3<f32>(0.0);
    r.uv = in.uv;
    r.lit = 1.0;
    r.lamp = 0.0;
    if (!has(F_RELIEF) || frame.surfaces.x <= 0.0 || lay.side >= 1.0) {
        return r;
    }
    var heights = 0u;
    for (var k = 0u; k < min(cell.count, 6u); k++) {
        let l = cell.layers[k];
        if (!covered(l)) {
            heights |= companions[l.x].more.x & (H_IN_ALPHA | H_IN_SURFACE);
        }
    }
    let to_eye = frame.camera.xyz - in.world;
    let dist = length(to_eye);
    let to = to_eye / max(dist, 1e-3);
    let facing = dot(to, n);
    let reach = frame.relief.z;
    let fade = (1.0 - smoothstep(reach * RELIEF_NEAR, reach, dist))
        * smoothstep(RELIEF_FLAT_AT, RELIEF_FULL_AT, facing) * (1.0 - lay.side);
    // The masks' coordinates per metre east and north.
    let det = lay.wdx.x * lay.wdy.y - lay.wdx.y * lay.wdy.x;
    if (heights == 0u || fade <= 0.0 || abs(det) < 1e-14) {
        return r;
    }
    let uv_e = (dx * lay.wdy.y - dy * lay.wdx.y) / det;
    let uv_n = (dy * lay.wdx.x - dx * lay.wdy.x) / det;
    let depth_m = frame.surfaces.x * fade;
    let along = -(to - n * facing) / max(facing, RELIEF_FULL_AT) * depth_m;
    let uv_along = uv_e * along.x + uv_n * along.y;
    var at = lay;
    let steps = (6.0 + 10.0 * (1.0 - facing)) * frame.relief.x;
    var was_depth = 0.0;
    var was_under = 0.0;
    var depth = 0.0;
    var hit = 0.0;
    for (var k = 0; k < GROUND_RELIEF_STEPS; k++) {
        at.p = lay.p + along * depth;
        let under = 1.0 - ground_height(cell, at, in.uv + uv_along * depth, dx, dy);
        if (depth >= under || depth >= 1.0) {
            let a = was_under - was_depth;
            let b = depth - under;
            hit = mix(was_depth, depth, clamp(a / max(a + b, 1e-4), 0.0, 1.0));
            break;
        }
        was_depth = depth;
        was_under = under;
        depth += 1.0 / steps;
    }
    r.shift = along * hit;
    r.uv = in.uv + uv_along * hit;
    let key = key_light(in.world, false);
    r.lamp = key.w;
    let l = key.xyz;
    let fl = dot(l, n);
    if (fl < 0.05 || hit <= 0.0) {
        return r;
    }
    let toward = (l - n * fl) / max(fl, 0.33) * depth_m;
    let uv_toward = uv_e * toward.x + uv_n * toward.y;
    var shade = 0.0;
    let walk = max(round(f32(GROUND_RELIEF_WALK) * frame.relief.x), 1.0);
    for (var k = 1; k <= GROUND_RELIEF_WALK; k++) {
        if (f32(k) > walk) {
            break;
        }
        let t = f32(k) / walk;
        let ray = hit * (1.0 - t);
        at.p = lay.p + r.shift + toward * hit * t;
        let under = 1.0 - ground_height(cell, at, r.uv + uv_toward * hit * t, dx, dy);
        shade = max(shade, (ray - under) * 7.0 * (1.0 - t * 0.5));
    }
    r.lit = 1.0 - RELIEF_SHADOW * clamp(shade, 0.0, 1.0) * fade;
    return r;
}

@fragment
fn fs_terrain(in: VsOut) -> GOut {
    let cell = cells[in.extra];
    if (frame.switches.y != 0u && inside_a_room(cell, in.world)) {
        discard;
    }
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let n0 = normalize(in.normal);
    var lay: Lay;
    lay.p = in.world;
    lay.wdx = dpdx(in.world);
    lay.wdy = dpdy(in.world);
    lay.side = 0.0;
    lay.east = 0.0;
    lay.turn = 0.0;
    if (has(F_TRIPLANAR)) {
        // By the triangle's own facing: the smoothed normal can face across a ridge's or a
        // foot's triangle and smear the picture along it.
        let face = normalize(cross(lay.wdx, lay.wdy)) * sign(dot(cross(lay.wdx, lay.wdy), n0));
        lay.side = 1.0 - smoothstep(TRIPLANAR_WHOLE, TRIPLANAR_FROM, face.z);
        let a = abs(face.xy) * abs(face.xy);
        lay.east = a.x / max(a.x + a.y, 1e-6);
    }
    if (has(F_MACRO)) {
        lay.turn = macro_turn(in.world.xy);
    }
    // Every picture is read where the view meets the ground's height.
    let raised = ground_relief(cell, in, lay, n0, dx, dy);
    lay.p += raised.shift;
    let uv = raised.uv;
    let blend_heights = has(F_HEIGHT_BLEND);
    var c = vec3<f32>(0.5);
    var rough = 0.9;
    var bent = vec2<f32>(0.0);
    var height = 0.5;
    var has_height = 0.0;
    var detail = 0.0;
    var heat = vec2<f32>(0.0);
    let water_drawn = has(F_WATER);
    // No water drawn on steep ground: retail's water picture there is rock, as a cliff's is.
    let cliff = select(0.0, 1.0 - smoothstep(0.62, 0.78, n0.z), water_drawn);
    // The distant ground's grain, from the layer that shows most: its picture read 6 and 17 times
    // larger, about its mean.
    let grain_k = select(0.0, smoothstep(DISTANT_FROM.x, DISTANT_FROM.y, distance(in.world, frame.camera.xyz)), has(F_DISTANT));
    var grain_layer = vec2<u32>(0u);
    var grain_share = 0.0;
    for (var k = 0u; k < min(cell.count, 6u); k++) {
        let l = cell.layers[k];
        let kind = min((l.z >> 8u) & 0xFFu, 10u);
        var g = ground_layer(l, lay, n0.z);
        // Under water drawn as water, retail's water picture is the bed: silt, the picture's own
        // light and dark kept, and the land's mud picture's grain and bend where it has one; on
        // steep ground, the land's bare rock.
        if (water_drawn && kind == 7u) {
            let bed = bed_layer(g, lay);
            if (cliff > 0.0) {
                g = mix_ground(bed, cliff_rock_layer(g, lay), cliff);
            } else {
                g = bed;
            }
        }
        if (k == 0u || l.y == NO_TEXTURE) {
            grain_layer = l.xw;
            grain_share = 1.0;
            c = g.colour;
            rough = g.rough;
            bent = g.bend;
            height = g.height;
            has_height = g.has;
            detail = detail_of(l, kind);
            heat = g.heat;
        } else {
            let rot = l.z & 3u;
            // Alpha zero is the overlay's, as the integer blend has it.
            let a = textureSampleGrad(textures[l.y], samp_clamp, rotate_uv(uv, rot),
                                      rotate_d(dx, rot) * mip_scale(), rotate_d(dy, rot) * mip_scale()).a;
            var w = 1.0 - a;
            if (blend_heights && max(g.has, has_height) > 0.0) {
                w = height_share(w, g.height, height);
            }
            c = mix(c, g.colour, w);
            // What the layers under it keep shrinks with it.
            grain_share *= 1.0 - w;
            if (w > grain_share) {
                grain_layer = l.xw;
                grain_share = w;
            }
            rough = mix(rough, g.rough, w);
            bent = mix(bent, g.bend, w);
            height = mix(height, g.height, w);
            has_height = max(has_height, g.has);
            detail = mix(detail, detail_of(l, kind), w);
            heat = mix(heat, g.heat, w);
        }
    }
    if (grain_k > 0.0) {
        let t = bitcast<f32>(grain_layer.y);
        let per_m = select(-1.0 / t, t / 24.0, t >= 0.0);
        let foot = distance(in.world, frame.camera.xyz) * 2.0 * frame.cluster_z.w / frame.params.w;
        let keep = grain_keep(per_m, foot);
        if (keep.x + keep.y > 0.0) {
            let slot = grain_layer.x;
            let mean = textureSampleLevel(textures[slot], samp_repeat, vec2<f32>(0.5), GRAIN_MEAN_LEVEL).rgb;
            var coarse = mean * (1.0 - 0.6 * keep.x - 0.4 * keep.y);
            if (keep.x > 0.0) {
                coarse += ground_read(slot, per_m / 6.0, lay).rgb * 0.6 * keep.x;
            }
            if (keep.y > 0.0) {
                coarse += ground_read(slot, per_m / 17.0, lay).rgb * 0.4 * keep.y;
            }
            let ratio = clamp(coarse / max(mean, vec3<f32>(1e-3)), vec3<f32>(0.45), vec3<f32>(1.7));
            c *= mix(vec3<f32>(1.0), ratio, grain_k);
        }
    }
    var bits = G_TERRAIN;
    if (cell.flags != 0u && !water_drawn) {
        bits |= G_WATER;
        rough = KIND_ROUGHNESS[7];
    }
    if (has(F_MACRO)) {
        c *= macro_tint(in.world.xy);
    }
    var emissive = 0.0;
    if (heat.x > 0.0) {
        // The cracks pulse slowly in their own red and orange, swell gently, brighten toward yellow
        // and widen as a surge rolls in, and flare where a flare site does (`lava.rs`).
        var lift = 1.0;
        var own = heat.x;
        if (has(F_OOZE)) {
            let flash = crack_surge(in.world);
            heat.x = min(heat.x * (1.0 + CRACK_SURGE_WIDEN * flash), 1.0);
            let flare = volcano_flare(in.world.xy);
            heat.y = min(mix(heat.y, 1.0, flash) + FLARE_HEAT.x * flare, 1.0);
            // A surge takes the glow's colour whole, not mixed with the picture's.
            own = mix(heat.x, smoothstep(0.0, CRACK_OWN, heat.x), flash);
            lift = (1.0 + CRACK_PULSE.z * (2.0 * ooze_noise(in.world.xy, CRACK_PULSE.x, CRACK_PULSE.y) - 1.0))
                * (1.0 + FLARE_HEAT.y * flare) * (1.0 + CRACK_SURGE_LIFT * flash);
        }
        let glow = molten_glow(heat, in.world.xy);
        c = mix(c, glow.rgb, own);
        emissive = min(glow.w * lift, 1.0);
        bits |= G_GLOWS;
    }
    if (raised.lamp > 0.5) {
        bits |= G_KEY_LAMP;
    }
    // The pictures' own bends are depth mapping's, as a pack material's are on an object.
    bent *= frame.relief.y;
    if (has(F_DETAIL)) {
        let dist = distance(in.world, frame.camera.xyz);
        let fade = 1.0 - smoothstep(frame.surfaces.y * 0.4, frame.surfaces.y, dist);
        if (fade > 0.0 && detail > 0.0) {
            let foot = dist * 2.0 * frame.cluster_z.w / frame.params.w;
            bent += detail_bend(in.world.xy, foot) * detail * fade;
        }
    }
    // A bend leans the retail triangle's normal by its east and north parts.
    let n = far_relief(in.world, normalize(vec3<f32>(n0.xy + bent * n0.z, n0.z)));
    c = far_look(in.world, c, n0);
    // Rougher where the ground's relief turns within the pixel, as an object's is.
    let held = pixel_rough(n, rough);
    var g = pack(c, n, select(held, rough, (bits & G_WATER) != 0u), 0.0, emissive, bits, in.material, in.cur, in.prev);
    g.albedo.a = raised.lit;
    return g;
}
