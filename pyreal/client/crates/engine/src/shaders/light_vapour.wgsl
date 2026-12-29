// Light vapour (`light_vapour.rs`): dust and whirls without the march.
//
// The bodies are summed (`vapour.wgsl`) at a small fixed cost, and dust's grains are laid over
// each body at the frame's own size, a card a body (`fs_dust_grains`): a few sheets of the
// march's specks through the body, and a fine mottle, shown where the summed picture holds dust.
//
// `diagnose.txt`'s `dustcards`: each ball is its own card (`fs_light_puff`). A pixel finds how thick its ball is along
// the view in closed form, from the eye (or the ball's near side) to what stands behind it, so it
// meets walls softly and holds with the eye inside it. The ball is lit once, in the vertex stage;
// the pixel wears it by the baked noise laid out from where its body stands, so the cards of one
// body read as one cloud. No march and no loop over balls a pixel, but as many cards over a
// pixel as balls stand there.

// How much of a body's thickness toward the light shades a ball, beside the summed table's.
const LIGHT_DEPTH: f32 = 1.6;
// How thick a ball is beside its strength, dust's and a whirl's, and its own lumps' share of its
// shade: a ball's noise is read once where the march reads it at every step.
const LIGHT_THICK: vec2<f32> = vec2<f32>(2.0, 1.6);
const LIGHT_LUMP: f32 = 0.4;
// Dust: its noise's cells round its middle before it repeats, how far its billows swing (the
// march's streaks even them out), and the pixels a grain must cover to show.
const LIGHT_DUST_ROUND: f32 = 8.0;
const LIGHT_DUST_EVEN: f32 = 0.6;
const LIGHT_GRAIN_PIXELS: f32 = 0.6;
// How much thicker dust is summed as its main look than in a crowd's stead.
const LIGHT_DUST_SUMMED: f32 = 1.7;
// How much of a puff standing alone in its body (`vapour_alone`) its thin haze fills, where the
// noise wears it away: the march's grains fill it there, so a plume trails. And how far alone
// it starts and is whole: a Dust Golem's puffs are under 0.45, a vent's trailing ones over 0.6.
const LIGHT_DUST_HAZE: f32 = 0.35;
const LIGHT_DUST_LONE: vec2<f32> = vec2<f32>(0.45, 0.65);
// Its grains beside the march's: how much finer, how much of the thin edge they fill, and how
// much thicker they are than the dust round them. A ball's slice holds a speck whole, where the
// march's steps each hold a share of it.
const LIGHT_GRAIN: vec3<f32> = vec3<f32>(1.6, 0.6, 1.2);

struct LightPuffOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) index: u32,
    // The sun's light and how thick the body is toward it; the sky's and overhead; the lamps'
    // and how strong the body is at the ball's middle.
    @location(2) @interpolate(flat) sun: vec4<f32>,
    @location(3) @interpolate(flat) sky: vec4<f32>,
    @location(4) @interpolate(flat) lamps: vec4<f32>,
    // Its colour, and its body's size.
    @location(5) @interpolate(flat) tint: vec4<f32>,
}

fn light_kind(i: u32) -> u32 {
    return select((particles[i].material >> 23u) & PUFF_KINDS, PUFF_ONLY, PUFF_ONLY != PUFF_KINDS);
}

// A card a ball: the rectangle round its outline, the whole screen with the eye in it.
@vertex
fn vs_light_puff(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> LightPuffOut {
    var out: LightPuffOut;
    out.index = i;
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    out.world = vec3<f32>(0.0);
    out.sun = vec4<f32>(0.0);
    out.sky = vec4<f32>(0.0);
    out.lamps = vec4<f32>(0.0);
    out.tint = vec4<f32>(0.0);
    let p = particles[i];
    let first = p.material & 0x7FFFu;
    let count = puff_count(first, (p.material >> 15u) & 0xFFu);
    let b = smokes_ball(i);
    if (i < first || i - first >= count || b.w <= 0.0 || p.alpha <= 0.0) {
        return out;
    }
    var lo = vec2<f32>(1e9);
    var hi = vec2<f32>(-1e9);
    if (!puff_outline(b, &lo, &hi)) {
        lo = vec2<f32>(-1.0);
        hi = vec2<f32>(1.0);
    }
    lo = max(lo, vec2<f32>(-1.0));
    hi = min(hi, vec2<f32>(1.0));
    if (hi.x <= lo.x || hi.y <= lo.y) {
        return out;
    }
    let corners = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    out.clip = vec4<f32>(mix(lo, hi, corners[vi]), 0.5, 1.0);
    let h = frame.inv_view_proj * out.clip;
    out.world = h.xyz / h.w;
    // Its light, once: the sun through its body, the sky from overhead, the lamps at its middle.
    let kind = light_kind(i);
    let fk = smokes_kind(kind);
    let indoor = p.cell != 0u;
    let here = b.xyz;
    let up = vec3<f32>(0.0, 0.0, 1.0);
    var shape = 0.0;
    var size = 0.0;
    for (var k = 0u; k < count; k++) {
        let o = smokes_ball(first + k);
        let q = (here - o.xyz) / max(o.w, 1e-3);
        let s2 = dot(q, q);
        if (s2 < 1.0) {
            shape += SMOKES_STRENGTH * clamp(particles[first + k].alpha, 0.0, 1.0) * (1.0 - s2) * (1.0 - s2);
        }
        size = max(size, particles[first + k].m2.y);
    }
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    let px = puff_lamp_px(vec4<f32>(here, 1.0));
    let at = select(frame.params.zw * 0.5, px, px.x >= 0.0);
    let depth = max(view_depth_at(here), 0.1);
    var vis = 0.0;
    var to_sun = 0.0;
    if (!indoor) {
        vis = 1.0;
        if (has(F_SHADOWS)) {
            vis = sun_shadow(here, frame.sun_dir.xyz, depth, at);
        }
        to_sun = smokes_depth(here, frame.sun_dir.xyz, first, count);
    }
    out.sun = vec4<f32>(sun * vis * smoothstep(-0.05, 0.05, frame.sun_dir.z), to_sun * LIGHT_DEPTH);
    sky *= 0.8;
    if (indoor) {
        sky = frame.indoor_light.rgb;
    }
    if (has(F_GI)) {
        let g = probe_light(here, up, indoor);
        sky = mix(sky, select(g.rgb, sky * 0.5 + g.rgb, indoor), g.a);
    }
    out.sky = vec4<f32>(sky, smokes_depth(here, up, first, count) * LIGHT_DEPTH);
    var lamps = vec3<f32>(0.0);
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        lamps = lamps_held_open(lamp_light(here, up, up, 1.0, vec3<f32>(0.0),
                                           G_VOLUME_LIT | select(0u, G_INDOOR, indoor), depth, at, false).diffuse,
                                indoor) * SMOKES_LAMPS * select(1.0, VAPOUR_WHIRL_LAMPS, kind == SMOKES_WHIRLING);
    }
    out.lamps = vec4<f32>(lamps, shape);
    let hue = pow(puff_tint(p.flags), vec3<f32>(fk.lift));
    let deep = max(mix(vec3<f32>(luma(hue)), hue, select(SMOKES_HUE, 1.0, fk.grit > 0.0)), vec3<f32>(0.0));
    out.tint = vec4<f32>(mix(vec3<f32>(SMOKES_DARKEST), vec3<f32>(1.0), deep) * fk.albedo,
                         max(size * SMOKES_REACH * SMOKES_SIZE, 0.05));
    return out;
}

// A ball's thickness along a view that passes `1 - a` (squared, over its reach) from its middle,
// up to `v` along it from its nearest point: `(a - v^2)^2` summed.
fn light_run(a: f32, v: f32) -> f32 {
    let v2 = v * v;
    return v * (a * a - v2 * (a * 2.0 / 3.0 - v2 * 0.2));
}

// A whirl at `r` from its middle, wound as `smokes_at` winds it: where its noise is read (xyz)
// and how much denser its arms and its heart are there (w); its disc's thickness there.
struct LightWhirl {
    at: vec4<f32>,
    thick: f32,
}

fn light_whirl(r: vec3<f32>, axis: vec3<f32>, size: f32, cells: f32) -> LightWhirl {
    let along = dot(r, axis);
    let q = r - axis * along;
    let rr = length(q);
    let u = normalize(cross(axis, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 1e-4, 0.0));
    let turn = atan2(dot(q, cross(axis, u)), dot(q, u)) - SMOKES_WHIRL.x * rr / size + frame.wind.w * SMOKES_WHIRL.y;
    let ring = smokes_cs(turn) * SMOKES_WHIRL_RING;
    let out = rr / size;
    let arms = mix(1.0, mix(0.3, 1.0, 0.5 + 0.5 * cos(SMOKES_WHIRL_ARMS * turn)), smoothstep(0.1, 0.7, out));
    return LightWhirl(vec4<f32>(ring, (rr + frame.wind.w * SMOKES_WHIRL.z) * cells + along * cells * 0.5,
                                arms * (1.0 + SMOKES_WHIRL_HEART * exp(-out / 0.3))),
                      max(size * (0.5 + 0.6 * out), 0.05));
}

// Dust's noise at `r` (turned with its body) from where it stands: laid round its middle, so it
// streaks as it turns, and rising.
fn light_dust_at(r: vec3<f32>, fk: SmokesKind, cells: f32) -> vec3<f32> {
    return vec3<f32>(atan2(r.y, r.x + 1e-5) * 0.15915494 * LIGHT_DUST_ROUND, length(r.xy) * cells,
                     (r.z - frame.wind.w * fk.rise / cells) * cells);
}

@fragment
fn fs_light_puff(in: LightPuffOut) -> PuffDrawn {
    // A pixel's width on the card, found before anything turns a pixel away.
    let across = length(dpdx(in.world));
    var drawn: PuffDrawn;
    drawn.colour = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    drawn.reactive = vec4<f32>(0.0);
    let i = in.index;
    let p = particles[i];
    let first = p.material & 0x7FFFu;
    let kind = light_kind(i);
    let fk = smokes_kind(kind);
    let b = smokes_ball(i);
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let wall = ice_room(in.clip.xy, 0.0);
    // Along the view from its nearest point to the ball's middle, over its reach: the eye at `bq`.
    let oc = (eye - b.xyz) / b.w;
    let bq = dot(oc, dir);
    let a = 1.0 - (dot(oc, oc) - bq * bq);
    if (a <= 0.0) {
        return drawn;
    }
    let h = sqrt(a);
    let v0 = max(bq, -h);
    let v1 = min(bq + wall / b.w, h);
    if (v1 <= v0) {
        return drawn;
    }
    let run = light_run(a, v1) - light_run(a, v0);
    let w = SMOKES_STRENGTH * clamp(p.alpha, 0.0, 1.0);
    // How strong its body is here: this ball's own share, and the others round its middle, which
    // thin out more slowly than it does.
    let most = w * a * a + max(in.lamps.w - w, 0.0) * mix(0.5, 1.0, a);
    let base = 1.0 - exp(-most * 2.0);
    let size = in.tint.w;
    let cells = min(fk.cells / size, SMOKES_FINEST);
    let erode = fk.erode * clamp(size / SMOKES_WISP, 0.35, 1.0);
    let indoor = p.cell != 0u;
    let toward = select(frame.sun_dir.xyz, vec3<f32>(0.0, 0.0, 1.0), indoor);
    let foot = puff_body(first);
    // Where the ball is seen: the middle of the view's run through it.
    var t = ((v0 + v1) * 0.5 - bq) * b.w;
    var dense = 0.0;
    var lump = 0.0;
    var albedo = 1.0;
    var thick = LIGHT_THICK.y;
    if (kind == SMOKES_WHIRLING) {
        let q = particles[first];
        let axis = vec3<f32>(q.m1.y, q.m2.z, q.m2.x);
        // Its disc is thin: read where the view is nearest its plane, and as thick as the disc
        // is over the whole run.
        let t0 = (v0 - bq) * b.w;
        let t1 = (v1 - bq) * b.w;
        let al = dot(eye - foot, axis);
        let da = dot(dir, axis);
        if (abs(da) > 1e-4) {
            t = mix(t, clamp(-al / da, t0, t1), 0.5);
        }
        let x = eye + dir * t;
        let here = light_whirl(x - foot, axis, size, cells);
        let ahead = light_whirl(x - foot + toward * size * SMOKES_LUMP * 0.5, axis, size, cells);
        let s0 = (al + t0 * da) / here.thick;
        let s1 = (al + t1 * da) / here.thick;
        let ds = s1 - s0;
        var disc = exp(-0.25 * (s0 + s1) * (s0 + s1));
        if (abs(ds) > 0.05) {
            disc = 0.8862269 * (puff_erf(s1) - puff_erf(s0)) / ds;
        }
        let n = smoothstep(0.25, 0.75, vapour_noise_at(here.at.xyz).x);
        dense = smoothstep(0.0, VAPOUR_SMOKE_EDGE, base - erode * (1.0 - n)) * here.at.w * disc;
        lump = smoothstep(0.0, SMOKES_EDGE,
                          base - erode * (1.0 - smoothstep(0.25, 0.75, vapour_noise_at(ahead.at.xyz).x)))
            * ahead.at.w * disc;
    } else {
        // Turned about its middle, the inner part further, as the march turns it.
        let r = eye + dir * t - foot;
        let turn = smokes_cs(frame.wind.w * fk.swirl + fk.twist * exp(-length(r.xy) / size));
        let spun = vec3<f32>(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x, r.z);
        let n = 0.5 + (smoothstep(0.25, 0.75, vapour_noise_at(light_dust_at(spun, fk, cells)).x) - 0.5) * LIGHT_DUST_EVEN;
        let ahead = light_dust_at(spun + toward * size * SMOKES_LUMP * 0.5, fk, cells);
        dense = smoothstep(0.0, SMOKES_EDGE, base - erode * (1.0 - n));
        lump = smoothstep(0.0, SMOKES_EDGE, base - erode * (1.0 - smoothstep(0.25, 0.75, vapour_noise_at(ahead).x)));
        // Grains, as the march's: specks a few centimetres across, where a pixel is no wider.
        let fine = across * (t + (v1 - v0) * b.w * 0.5) / max(distance(in.world, eye), 1e-3);
        let shown = 1.0 - smoothstep(0.5, 1.0, fine * SMOKES_GRAIN * LIGHT_GRAIN.x * LIGHT_GRAIN_PIXELS);
        if (fk.grit > 0.0 && shown > 0.0) {
            let g = smoothstep(0.66, 0.88, smoke_value(spun * SMOKES_GRAIN * LIGHT_GRAIN.x)) * shown;
            dense = max(dense, g * LIGHT_GRAIN.y * smoothstep(0.05, 0.4, base))
                * mix(1.0, 1.0 + LIGHT_GRAIN.z * g, fk.grit);
            albedo = mix(1.0, 1.0 - 0.45 * g, fk.grit);
        }
        thick = LIGHT_THICK.x;
    }
    // As thick whatever share of its body each ball holds, but for its thin edge.
    let tau = fk.thick * thick * dense * w * run / max(most, VAPOUR_SMOKE_THIN);
    let alpha = 1.0 - exp(-tau);
    if (alpha < 0.002) {
        return drawn;
    }
    // Deeper in its body's shade the further from the light, and behind its own lumps.
    let x = eye + dir * t;
    let off = (x - b.xyz) / b.w;
    let own = w * 0.8;
    let shade = vapour_shade(kind) * fk.thick * SMOKES_FAR;
    let ts = max(in.sun.w - own * dot(off, frame.sun_dir.xyz) * 2.0, 0.0) * shade + lump * LIGHT_LUMP;
    let tu = max(in.sky.w - own * off.z * 2.0, 0.0) * shade + lump * select(0.5, 1.0, indoor) * LIGHT_LUMP;
    let mu = dot(dir, frame.sun_dir.xyz);
    let phase = mix(smokes_phase(mu, 0.7), smokes_phase(mu, -0.2), 1.0 - fk.forward);
    let lit = in.tint.rgb * albedo
        * (in.sun.rgb * phase * smokes_through(ts) + in.sky.rgb * smokes_through(tu) + in.lamps.rgb);
    var colour = through_air(lit, x, dir, indoor);
    if (frame.umbrae[0].w > 0.0) {
        colour *= umbra(x);
    }
    drawn.colour = vec4<f32>(colour * alpha, 1.0 - alpha);
    drawn.reactive = vec4<f32>(clamp(alpha * PUFF_REACTIVE, 0.0, 1.0));
    return drawn;
}

// Dust's grains over its summed body: how many sheets of specks stand through it, how far apart
// (over its reach), how dark a speck is beside the dust and how much of what is behind it hides.
const GRAINS_SHEETS: i32 = 3;
const GRAINS_APART: f32 = 0.45;
const GRAINS_DARK: f32 = 0.45;
const GRAINS_HIDE: f32 = 0.45;
// The pixels across, of a frame 1080 lines high, at which a speck near the eye starts to fade,
// and is gone: by how large it looks, whatever the frame's size.
const GRAINS_LARGE: vec2<f32> = vec2<f32>(5.0, 12.0);
// Its mottle: how much finer than its grains, and how much it hides.
const GRAINS_MOTTLE: vec2<f32> = vec2<f32>(2.5, 0.2);
// Where the lamps light a body unevenly, how bright a speck is beside the dust round it where it
// is left out and where it is whole: a lamp lights the dust there, and the speck's light, taken
// at its body's middle, has none of it. And how much brighter than its middle's whole light the
// lamps light its brightest ball where that starts, and where it holds in full.
const GRAINS_LAMPLIT: vec4<f32> = vec4<f32>(0.2, 0.4, 0.5, 1.5);

struct GrainsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // Its first ball, and its group's slot of the small picture.
    @location(1) @interpolate(flat) body: vec2<u32>,
    // Its middle and reach.
    @location(2) @interpolate(flat) round: vec4<f32>,
    // Its light at its middle times its colour, and its size.
    @location(3) @interpolate(flat) lit: vec4<f32>,
    // How unevenly the lamps light it, 0 to 1.
    @location(4) @interpolate(flat) uneven: f32,
}

// A card a body, by its first ball (the low 15 bits) and its slot (from bit 24).
@vertex
fn vs_dust_grains(@builtin(vertex_index) vi: u32, @builtin(instance_index) v: u32) -> GrainsOut {
    let first = v & 0x7FFFu;
    let p = particles[first];
    let count = puff_count(first, (p.material >> 15u) & 0xFFu);
    let b = puff_bounds(first);
    let corners = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    var out: GrainsOut;
    out.body = vec2<u32>(first, v >> 24u);
    out.clip = vec4<f32>(mix(b.xy, b.zw, corners[vi]), 0.5, 1.0);
    let h = frame.inv_view_proj * out.clip;
    out.world = h.xyz / h.w;
    if (b.z <= b.x || b.w <= b.y) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    // Its middle by its balls' strength, its reach round that, and its size.
    var mid = vec3<f32>(0.0);
    var weight = 1e-5;
    var size = 0.0;
    for (var k = 0u; k < count; k++) {
        let o = smokes_ball(first + k);
        let w = clamp(particles[first + k].alpha, 0.0, 1.0) * o.w;
        mid += o.xyz * w;
        weight += w;
        size = max(size, particles[first + k].m2.y);
    }
    mid /= weight;
    var reach = 0.0;
    for (var k = 0u; k < count; k++) {
        let o = smokes_ball(first + k);
        reach = max(reach, distance(o.xyz, mid) + o.w * 0.7);
    }
    out.round = vec4<f32>(mid, max(reach, 0.1));
    // The light at its middle, once.
    let fk = smokes_kind(PUFF_DUST);
    let indoor = p.cell != 0u;
    let up = vec3<f32>(0.0, 0.0, 1.0);
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    let px = puff_lamp_px(vec4<f32>(mid, 1.0));
    let at = select(frame.params.zw * 0.5, px, px.x >= 0.0);
    let depth = max(view_depth_at(mid), 0.1);
    var vis = 0.0;
    if (!indoor) {
        vis = 1.0;
        if (has(F_SHADOWS)) {
            vis = sun_shadow(mid, frame.sun_dir.xyz, depth, at);
        }
    }
    sky *= 0.8;
    if (indoor) {
        sky = frame.indoor_light.rgb;
    }
    if (has(F_GI)) {
        let g = probe_light(mid, up, indoor);
        sky = mix(sky, select(g.rgb, sky * 0.5 + g.rgb, indoor), g.a);
    }
    var lamps = vec3<f32>(0.0);
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        lamps = lamps_held_open(lamp_light(mid, up, up, 1.0, vec3<f32>(0.0),
                                           G_VOLUME_LIT | select(0u, G_INDOOR, indoor), depth, at, false).diffuse,
                                indoor) * SMOKES_LAMPS;
    }
    // How much brighter the lamps light its brightest ball than its middle, beside all its light.
    var most = 0.0;
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        for (var k = 0u; k < count; k++) {
            let o = smokes_ball(first + k);
            if (particles[first + k].alpha < 0.05) {
                continue;
            }
            let on = puff_lamp_px(vec4<f32>(o.xyz, 1.0));
            most = max(most, luma(lamps_held_open(
                lamp_light(o.xyz, up, up, 1.0, vec3<f32>(0.0), G_VOLUME_LIT | select(0u, G_INDOOR, indoor),
                           max(view_depth_at(o.xyz), 0.1), select(frame.params.zw * 0.5, on, on.x >= 0.0), false).diffuse,
                indoor)) * SMOKES_LAMPS);
        }
    }
    let even = luma(sun * vis * smoothstep(-0.05, 0.05, frame.sun_dir.z) * 0.5 + sky * 0.7 + lamps);
    out.uneven = smoothstep(GRAINS_LAMPLIT.z, GRAINS_LAMPLIT.w, (most - luma(lamps)) / max(even, 1e-6));
    let hue = pow(puff_tint(p.flags), vec3<f32>(fk.lift));
    let tint = mix(vec3<f32>(SMOKES_DARKEST), vec3<f32>(1.0), max(hue, vec3<f32>(0.0))) * fk.albedo;
    out.lit = vec4<f32>(tint * (sun * vis * smoothstep(-0.05, 0.05, frame.sun_dir.z) * 0.5 + sky * 0.7 + lamps),
                        max(size * SMOKES_REACH * SMOKES_SIZE, 0.05));
    return out;
}

@fragment
fn fs_dust_grains(in: GrainsOut) -> PuffDrawn {
    let across = length(dpdx(in.world));
    var drawn: PuffDrawn;
    drawn.colour = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    drawn.reactive = vec4<f32>(0.0);
    // How much dust the summed picture holds here.
    let block = vapour_block();
    let texel = clamp(vec2<i32>(in.clip.xy) / block, vec2<i32>(0), vapour_size() - 1);
    let held = textureLoad(vapour_half, vapour_origin(in.body.y) + texel, 0);
    let dust = 1.0 - held.a;
    if (dust < 0.02) {
        return drawn;
    }
    let fk = smokes_kind(PUFF_DUST);
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let wall = ice_room(in.clip.xy, 0.0);
    let foot = puff_body(in.body.x);
    let size = in.lit.w;
    let nearest = dot(in.round.xyz - eye, dir);
    let wide = across / max(distance(in.world, eye), 1e-3);
    var shows = 1.0;
    for (var k = 0; k < GRAINS_SHEETS; k++) {
        // From its near side on, or from in front of the eye where the eye is in it.
        let t = max(nearest - GRAINS_APART * in.round.w, 0.3 * in.round.w) + f32(k) * GRAINS_APART * in.round.w;
        if (t > wall) {
            continue;
        }
        let x = eye + dir * t;
        // Within its body, thinning to its reach.
        let within = 1.0 - smoothstep(0.55, 1.0, distance(x, in.round.xyz) / in.round.w);
        let speck = wide * t * SMOKES_GRAIN * LIGHT_GRAIN.x;
        let shown = (1.0 - smoothstep(0.5, 1.0, speck * LIGHT_GRAIN_PIXELS))
            * smoothstep(1.0 / GRAINS_LARGE.y, 1.0 / GRAINS_LARGE.x, speck * frame.params.w / 1080.0);
        let r = x - foot;
        let turn = smokes_cs(frame.wind.w * fk.swirl + fk.twist * exp(-length(r.xy) / size));
        let spun = vec3<f32>(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x, r.z);
        let g = smoothstep(0.66, 0.88, smoke_value(spun * SMOKES_GRAIN * LIGHT_GRAIN.x + f32(k) * 17.3));
        shows *= 1.0 - g * within * shown * GRAINS_HIDE;
    }
    // A fine even mottle through its middle, as the march's many steps of grains add up to.
    let tm = max(nearest, 0.3 * in.round.w);
    if (tm <= wall) {
        let r = eye + dir * tm - foot;
        let turn = smokes_cs(frame.wind.w * fk.swirl + fk.twist * exp(-length(r.xy) / size));
        let spun = vec3<f32>(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x, r.z)
            * SMOKES_GRAIN * GRAINS_MOTTLE.x;
        let m = smoke_value(spun) * 0.6 + smoke_value(spun * 2.1 + 31.7) * 0.4;
        let fine = wide * tm * SMOKES_GRAIN * GRAINS_MOTTLE.x * 2.1;
        shows *= 1.0 - smoothstep(0.2, 0.9, m) * (1.0 - smoothstep(0.5, 1.0, fine * LIGHT_GRAIN_PIXELS))
            * GRAINS_MOTTLE.y;
    }
    let alpha = (1.0 - shows) * smoothstep(0.02, 0.35, dust);
    if (alpha < 0.002) {
        return drawn;
    }
    let x = eye + dir * max(nearest, 0.1);
    let indoor = particles[in.body.x].cell != 0u;
    var colour = through_air(in.lit.rgb * GRAINS_DARK, x, dir, indoor);
    if (frame.umbrae[0].w > 0.0) {
        colour *= umbra(x);
    }
    // Under uneven lamps, a speck far darker than the dust round it (the summed picture's) is
    // left out.
    let shown = alpha * mix(1.0, smoothstep(GRAINS_LAMPLIT.x, GRAINS_LAMPLIT.y,
                                            luma(colour) / max(luma(held.rgb / dust), 1e-6)), in.uneven);
    drawn.colour = vec4<f32>(colour * shown, 1.0 - shown);
    drawn.reactive = vec4<f32>(clamp(shown * PUFF_REACTIVE, 0.0, 1.0));
    return drawn;
}
