// Bodies of fire as cards, the light look (`fire_cards.rs`): each cone of a body's fire
// (`body_fire.rs`'s points) is one card through its axis, turned to the eye. A pixel finds the
// cone's section there in closed form, torn by two looks into the baked noise (`vapour.wgsl`'s)
// rising through it, and takes the fire's depth along the view from the section: no march and no
// loop. A hearth's sparks are small cards of their own.

// A hearth's sparks, as `body_fire.wgsl`'s.
const FIRE_CARD_SPARKS: u32 = 18u;
// How far past its cone a card reaches, in its body's flame widths: each side at its foot and at
// its tip (the noise tears it most there), over its tip and under its foot.
const FIRE_CARD_PAD: vec4<f32> = vec4<f32>(0.45, 1.2, 1.4, 0.3);
// How far toward the eye a card stands from its cone's axis, in the cone's widths there.
const FIRE_CARD_FRONT: f32 = 0.6;
// A wreath's flames against its band's height and light: cards add where its band is one fire.
const FIRE_CARD_WREATH: vec2<f32> = vec2<f32>(0.8, 0.5);
// A hearth's flames against the march's: wider at their feet, where the march runs them together,
// and lower. A creature's are longer, so a limb's run together.
const FIRE_CARD_BED: vec2<f32> = vec2<f32>(1.5, 0.9);
const FIRE_CARD_LIMB: f32 = 1.3;
// A view's mean depth in the fire over its deepest point's, and how far the baked noise swings
// beside the march's.
const FIRE_CARD_MEAN: f32 = 0.65;
const FIRE_CARD_SWING: f32 = 1.5;
// A view's mean heat from its depth in the fire, over its deepest point's.
const FIRE_CARD_DEEP: f32 = 0.9;
// How deep in, in flame widths, its edge is as thick as the march's many looks leave it; and how
// far the noise swings its heat (the march's 0.6 is evened out along the view).
const FIRE_CARD_SOFT: f32 = 0.4;
const FIRE_CARD_MOTTLE: f32 = 0.6;
// A covered cone's tip against its foot, and how much wider a trail's length is, in flame widths.
const FIRE_CARD_STACKED: f32 = 0.7;
const FIRE_CARD_TRAIL: f32 = 0.25;
// A whirling cone's foot against its swing.
const FIRE_CARD_WOUND: f32 = 0.8;

struct FireCardOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // x across from its axis and y up it from its foot, metres (a spark's: in its widths); z -1 to
    // 1 along the card.
    @location(1) at: vec3<f32>,
    // Its foot's and tip's widths, its length and its body's flames' width (a spark's: its light).
    @location(2) @interpolate(flat) shape: vec4<f32>,
    // rgb its flicker now; a how nearly it is seen end on.
    @location(3) @interpolate(flat) flick: vec4<f32>,
    // Its body's middle and whirl, radians a second.
    @location(4) @interpolate(flat) centre: vec4<f32>,
    // Its body's record and its own kind (5 a cone, 6 a length of trail, 0 a spark).
    @location(5) @interpolate(flat) ids: vec2<u32>,
    // Its share of the light where its body's cones overlap.
    @location(6) @interpolate(flat) share: f32,
}

@vertex
fn vs_fire_card(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> FireCardOut {
    let f = flames[i];
    let kind = f.flags & 255u;
    let quad = vi / 6u;
    let corner = array<vec2<f32>, 6>(vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 1.0),
                                     vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0))[vi % 6u];
    let t = frame.sun_light.w;
    let eye = frame.camera.xyz;
    var out: FireCardOut;
    out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    out.ids = vec2<u32>(i, 0u);
    out.share = 1.0;
    if (quad > 0u) {
        // A hearth's sparks, one a quad, where `hearth_sparks` has them.
        if (kind != 7u) {
            return out;
        }
        let n = f.flags >> 16u;
        let fi = f32(quad - 1u);
        let s = f32(f.seed & 1023u);
        let life = mix(0.9, 2.0, fire_hash3(vec3<f32>(fi, s, 1.0)));
        let cycle = t / life + fire_hash3(vec3<f32>(fi, s, 2.0));
        let round = floor(cycle);
        let age = cycle - round;
        if (n == 0u || fire_hash3(vec3<f32>(fi, round, s + 3.0)) > 0.4) {
            return out;
        }
        let h = vec3<f32>(fire_hash3(vec3<f32>(fi, round, s + 4.0)), fire_hash3(vec3<f32>(fi, round, s + 5.0)),
                          fire_hash3(vec3<f32>(fi, round, s + 6.0)));
        let pt = flames[i + 1u + min(u32(h.x * f32(n)), n - 1u)];
        let a = h.y * 6.2831853;
        let rise = 1.0 - (1.0 - age) * (1.0 - age);
        let sway = vec2<f32>(sin(age * 7.0 + a), cos(age * 5.0 + a * 1.7)) * 0.06 * age;
        let p = pt.base + vec3<f32>(vec2<f32>(cos(a), sin(a)) * pt.reach * h.z + sway,
                                    pt.height * (0.3 + 1.2 * mix(0.6, 1.0, h.z) * rise));
        let to = p - eye;
        let d = length(to);
        let fwd = to / max(d, 1e-4);
        var right = cross(fwd, vec3<f32>(0.0, 0.0, 1.0));
        right = select(vec3<f32>(1.0, 0.0, 0.0), normalize(right), length(right) > 1e-4);
        let up = cross(right, fwd);
        // A pixel or so wide however far; its card five of its widths each way, for its glow.
        let w = max(0.006, d * 0.0012);
        let xy = vec2<f32>(corner.x, corner.y * 2.0 - 1.0) * 5.0;
        let world = p + (right * xy.x + up * xy.y) * w;
        let fade = smoothstep(0.0, 0.08, age) * (1.0 - smoothstep(0.5, 1.0, age));
        let twinkle = 0.75 + 0.25 * sin(t * 23.0 + fi * 3.1);
        var flick = vec3<f32>(1.0);
        if ((f.flags & 512u) != 0u) {
            flick = flicker(1u, f.seed, f32((f.flags >> 10u) & 63u));
        }
        out.clip = frame.view_proj * vec4<f32>(world, 1.0);
        out.world = world;
        out.at = vec3<f32>(xy, 0.0);
        out.shape = vec4<f32>(fire_colour(1.0 - age * 0.9) * fade * twinkle * SPARK_GAIN * flick, 0.0);
        out.centre = vec4<f32>(f.base, 0.0);
        return out;
    }
    if (kind != 5u && kind != 6u) {
        return out;
    }
    // Its body's record, so many before its own.
    let b = i - ((f.flags >> 10u) & 63u);
    let body = flames[b];
    let bk = body.flags & 255u;
    let size = max(body.reach, 0.02);
    let spin = select(f32((body.flags >> 10u) & 63u) * 0.25, 0.0, bk == 7u);
    var p0 = f.base;
    var run = vec3<f32>(0.0, 0.0, f.height);
    var r0 = f.reach;
    var r1 = bitcast<f32>(f.colour);
    if (kind == 6u) {
        run = vec3<f32>(f.height, bitcast<f32>(f.colour), bitcast<f32>(f.seed));
        r1 = r0 * f32(f.flags >> 16u) / 65535.0;
        // As wide as the march's union with its body's flame leaves it.
        r0 += FIRE_CARD_TRAIL * size;
        r1 += FIRE_CARD_TRAIL * size;
    } else {
        out.share = f32(f.flags >> 16u) / 65535.0;
        if (bk == 8u) {
            // A wreath's flames go round its ring as its puffs do, each rising and falling.
            let w = p0.xy - body.base.xy;
            let a = spin * t;
            let cs = vec2<f32>(cos(a), sin(a));
            p0 = vec3<f32>(body.base.xy + vec2<f32>(w.x * cs.x - w.y * cs.y, w.x * cs.y + w.y * cs.x), p0.z);
            run.z *= FIRE_CARD_WREATH.x
                * mix(0.6, 1.3, fire_noise3(vec3<f32>(f32(i - b) * 1.7, t * 0.4, f32(body.seed & 255u))));
            r1 = r0 * 0.15;
            out.share *= FIRE_CARD_WREATH.y;
        } else {
            // A whirling cone winds round its axis as it rises: a column as wide as it swings.
            let swing = max(bitcast<f32>(f.seed), 0.0);
            r0 += swing * FIRE_CARD_WOUND;
            r1 += swing;
            // A cone the others cover tapers less, so a limb's flames run together.
            let covered = clamp(1.0 / max(out.share * out.share, 1e-3) - 1.0, 0.0, 1.0);
            r1 = max(r1, r0 * FIRE_CARD_STACKED * covered);
            r0 *= select(1.0, FIRE_CARD_BED.x, bk == 7u);
            run *= select(FIRE_CARD_LIMB, FIRE_CARD_BED.y, bk == 7u);
        }
    }
    var flick = vec3<f32>(1.0);
    if ((body.flags & 512u) != 0u) {
        if (bk == 7u) {
            flick = flicker(1u, body.seed, f32((body.flags >> 10u) & 63u));
        } else {
            flick = flicker(3u, body.seed, body.reach * 30.0);
        }
    }
    // The card: through the cone's axis, as much of it across the view as shows.
    let len = max(length(run), 1e-3);
    let axis = run / len;
    let e = normalize(eye - (p0 + run * 0.5));
    let along = dot(axis, e);
    let alt = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(e.z) < 0.9);
    var u = axis - e * along;
    u = select(alt - e * dot(alt, e), u, length(u) > 0.02);
    u = normalize(u);
    let side = cross(e, u);
    let wide = corner.x * mix(r0 + FIRE_CARD_PAD.x * size, r1 + FIRE_CARD_PAD.y * size, corner.y);
    let under = r0 + FIRE_CARD_PAD.w * size;
    let over = r1 + FIRE_CARD_PAD.z * size;
    // Brought toward the eye by a share of the cone's width, so what stands before its axis but
    // behind its near side does not cut it.
    let world = p0 + run * corner.y + u * mix(-under, over, corner.y) + side * wide
        + e * (FIRE_CARD_FRONT * mix(r0, r1, corner.y));
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.at = vec3<f32>(wide, mix(-under, len + over, corner.y), corner.y * 2.0 - 1.0);
    out.shape = vec4<f32>(r0, r1, len, size);
    out.flick = vec4<f32>(flick, smoothstep(0.85, 0.99, abs(along)));
    out.centre = vec4<f32>(body.base, spin);
    out.ids = vec2<u32>(b, kind);
    return out;
}

// The light a card of a body's fire adds at pixel `in.clip`.
fn fire_card_seen(in: FireCardOut) -> vec4<f32> {
    let body = flames[in.ids.x];
    let bk = body.flags & 255u;
    let hearth = bk == 7u;
    let wreath = bk == 8u;
    // How far behind the card what stands there is.
    let depth = textureLoad(g_depth, vec2<i32>(in.clip.xy), 0);
    var behind = 1e9;
    if (depth > 0.0) {
        let ndc = vec2<f32>(in.clip.x / frame.params.z * 2.0 - 1.0, 1.0 - in.clip.y / frame.params.w * 2.0);
        let h = frame.inv_view_proj * vec4<f32>(ndc, depth, 1.0);
        behind = view_depth_at(h.xyz / h.w) - view_depth_at(in.world);
    }
    let fog = 1.0 - fog_amount(distance(in.centre.xy, frame.camera.xy));
    if (in.ids.y == 0u) {
        let d = length(in.at.xy);
        return vec4<f32>(in.shape.rgb * (exp(-d * d) + 0.12 * exp(-d * 0.6)) * fog, 1.0);
    }
    let t = frame.sun_light.w;
    let size = in.shape.w;
    let len = in.shape.z;
    let x = abs(in.at.x);
    let up = clamp(in.at.y / len, 0.0, 1.0);
    // The cone's section through its axis; seen end on, its round foot.
    var d = fire_cone(vec3<f32>(x, 0.0, in.at.y), in.shape.x, in.shape.y, len);
    var foot = 1.0 - up;
    if (in.ids.y == 6u) {
        let r = mix(in.shape.x, in.shape.y, up);
        foot = mix(0.2, 0.65, clamp(r * 2.8 / (size * 1.4), 0.0, 1.0));
    }
    let round = length(vec2<f32>(x, in.at.z * (in.shape.x + size))) - in.shape.x;
    d = mix(d, round, in.flick.a);
    foot = mix(foot, 0.6, in.flick.a);
    // The noise rising through it where the card stands, as the march's.
    var o = in.world - in.centre.xyz;
    let spin = in.centre.w;
    if (spin > 0.0) {
        let a = select(spin, -spin, wreath) * t - o.z * 6.2831853 / select(size * 8.0, 1e4, wreath);
        let cs = vec2<f32>(cos(a), sin(a));
        o = vec3<f32>(o.x * cs.x - o.y * cs.y, o.x * cs.y + o.y * cs.x, o.z);
    }
    let stretch = vec3<f32>(1.0, 1.0, 0.5) / (size * 1.3);
    let s = f32(body.seed & 1023u) * 0.731;
    let rise = t * 0.45 * sqrt(19.6 * size) * stretch.z;
    let q = o * stretch + vec3<f32>(s, -s, -rise);
    let n1 = vapour_noise_at(q);
    let n2 = vapour_noise_at(q * 2.3 + vec3<f32>(0.0, rise * 0.45, -rise * 0.7));
    let turb = (n1.x * 0.6 + n2.x * 0.4 - 0.5) * FIRE_CARD_SWING;
    let tear = size * 1.8;
    d += turb * tear * (0.4 + 1.3 * (1.0 - foot)) * select(1.0, WREATH_TORN, wreath);
    if (spin > 0.0 && !wreath) {
        d += sin(2.0 * atan2(o.y, o.x) + n1.x * 2.0) * size * 0.5;
    }
    let inside = -d;
    if (inside <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let dense = clamp(inside / (size * 0.3), 0.0, 1.0) * smoothstep(0.0, FIRE_CARD_SOFT * size, inside);
    // The view's length through a round fire so deep here, fading where it meets what stands in
    // it and as the eye comes into it.
    let chord = 2.0 * sqrt(inside * (inside + 2.0 * x));
    let near = clamp(view_depth_at(in.world) / (size * 2.0) - 0.25, 0.0, 1.0);
    let k = dense * FIRE_CARD_MEAN * chord / size * clamp(behind / (size * 0.6), 0.0, 1.0) * near;
    let heat = clamp(foot * select(0.45, 0.58, hearth || wreath) + dense * 0.55 * FIRE_CARD_DEEP
                     - select(0.4, WREATH_COOL, wreath) + (0.5 * (n1.y + n2.y) - 0.5) * FIRE_CARD_MOTTLE, 0.0, 1.0);
    let tint = vec3<f32>(f32(body.colour & 255u), f32((body.colour >> 8u) & 255u),
                         f32((body.colour >> 16u) & 255u)) / 255.0;
    var c = body_fire_colour(heat, tint);
    if (hearth || wreath) {
        c = hearth_colour(heat);
    }
    var light = c * (0.06 + 2.6 * pow(heat, 2.5)) * (1.0 - exp(-FIRE_THICK * k)) / FIRE_THICK;
    light *= FIRE_GLOW * in.flick.rgb * FLAME_GAIN;
    light /= 1.0 + max(light.r, max(light.g, light.b)) / FIRE_PEAK;
    return vec4<f32>(light * in.share * fog, 1.0);
}

@fragment
fn fs_fire_card(in: FireCardOut) -> SortedOut {
    return sorted_out(fire_card_seen(in), true);
}

@fragment
fn fs_fire_card_oit(in: FireCardOut) -> OitOut {
    return oit_out(fire_card_seen(in), true, in.world);
}
