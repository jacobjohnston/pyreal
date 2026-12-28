// A creature's smoke as lit cards (`smoke_cards.rs`), its look on Enhanced and on Volumetric.
//
// A card a ball, drawn into the summed vapour's small picture and laid over the frame as that is.
// A ball's light is the balls' table's (`fs_vapour_light`), read once at its card's corners. A
// pixel of a card works out its own ball alone: its Gaussian's thickness along the view up to what
// is behind it in closed form, worn by three looks into the baked noise. No pixel loops over balls.

// How much of the strength of the balls round a ball holds out to its rim.
const SMOKE_CARD_ROUND: f32 = 0.5;
// How far from a ball's middle, over its reach, an eye still takes the whole picture for its card.
const SMOKE_CARD_WHOLE: f32 = 1.2;

struct SmokeCardOut {
    @builtin(position) clip: vec4<f32>,
    // Its middle from the eye, and its reach.
    @location(0) @interpolate(flat) at: vec4<f32>,
    // Its spread, how thick it is a metre at its middle, its strength, and its body's strength at
    // its middle.
    @location(1) @interpolate(flat) own: vec4<f32>,
    // The sun's, the sky's and the lamps' light off it through the air, pre-exposed; how thick its
    // body is toward the sun, overhead, and itself through half of it.
    @location(2) @interpolate(flat) sun: vec4<f32>,
    @location(3) @interpolate(flat) sky: vec4<f32>,
    @location(4) @interpolate(flat) lamps: vec4<f32>,
    // The air's own light before it, and whether it stands in a room.
    @location(5) @interpolate(flat) air: vec4<f32>,
    // Where its body stands from the eye, and its noise's scale.
    @location(6) @interpolate(flat) body: vec4<f32>,
    @location(7) @interpolate(flat) slot: u32,
}

// Column `v`'s ball's card (its slot above bit 24), on the ball's near side so an eye in it sees it.
@vertex
fn vs_smoke_card(@builtin(vertex_index) vi: u32, @builtin(instance_index) v: u32) -> SmokeCardOut {
    let c = v & 0xFFFu;
    var out: SmokeCardOut;
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    let s = vapour_row(c, 4);
    let body = vapour_row(c, 7);
    if (s.w <= 0.0 || u32(body.z) != PUFF_SMOKE) {
        return out;
    }
    let ball_of = vapour_of(c);
    let own = vapour_row(c, 5);
    let eye = frame.camera.xyz;
    let here = eye + s.xyz;
    let dir = normalize(s.xyz);
    // Its body's strength along the view through its middle, of the balls near it in depth.
    let first = c - (ball_of.y - ball_of.x);
    let along = dot(s.xyz, dir);
    var round = 0.0;
    for (var k = 0u; k < min(ball_of.z, 32u); k++) {
        let o = vapour_row(first + k, 4);
        let w = vapour_row(first + k, 5);
        let t = dot(o.xyz, dir);
        let off2 = dot(o.xyz, o.xyz) - t * t;
        let spread2 = max(w.x * w.x, 1e-6);
        round += w.w * exp(-0.5 * (off2 + (t - along) * (t - along)) / spread2)
            * (1.0 - smoothstep(VAPOUR_RIM, 1.0, off2 / max(o.w * o.w, 1e-6)));
    }
    let indoor = body.w > 0.5;
    var through = vec3<f32>(1.0);
    var before = vec3<f32>(0.0);
    if (!indoor) {
        if (has(F_ATMOSPHERE)) {
            before = aerial(vec3<f32>(0.0), here, dir);
            through = aerial(vec3<f32>(1.0), here, dir) - before;
        } else {
            let fog = fog_amount(distance(here.xy, eye.xy));
            through = vec3<f32>(1.0 - fog);
            before = sky_colour(dir) * fog;
        }
    }
    var kept = pre_exposure();
    if (frame.umbrae[0].w > 0.0) {
        kept *= umbra(here);
    }
    let tint = vapour_row(c, 3).rgb * through * kept;
    let sun = vapour_row(c, 0);
    let sky = vapour_row(c, 1);
    let lamps = vapour_row(c, 2);
    out.at = s;
    out.own = vec4<f32>(own.x, own.z, own.w, round);
    out.sun = vec4<f32>(sun.rgb * tint, sun.w);
    out.sky = vec4<f32>(sky.rgb * tint, sky.w);
    out.lamps = vec4<f32>(lamps.rgb * tint, lamps.w);
    out.air = vec4<f32>(before * pre_exposure(), select(0.0, 1.0, indoor));
    out.body = vec4<f32>(puff_body(ball_of.x) - eye, body.x);
    out.slot = v >> 24u;
    let uv = vec2<f32>(vec2<u32>((0x32u >> vi) & 1u, (0x2Cu >> vi) & 1u));
    out.clip = frame.view_proj * vec4<f32>(mist_card(here, s.w, uv), 1.0);
    // An eye in it or nearly so sees it on every side: the whole picture.
    if (dot(s.xyz, s.xyz) < s.w * s.w * SMOKE_CARD_WHOLE * SMOKE_CARD_WHOLE) {
        out.clip = vec4<f32>(uv * 2.0 - 1.0, 0.5, 1.0);
    }
    return out;
}

// A card's ball along pixel `px`'s view: its light, pre-exposed and premultiplied, and how much of
// what is behind it shows.
fn smoke_card_seen(in: SmokeCardOut, px: vec2<f32>) -> vec4<f32> {
    let none = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, 0.5, 1.0);
    let dir = normalize(h.xyz / h.w - frame.camera.xyz);
    let wall = ice_room(px, 0.0);
    let s = in.at;
    let along = dot(s.xyz, dir);
    let off2 = dot(s.xyz, s.xyz) - along * along;
    if (off2 >= s.w * s.w || along < -s.w || along - s.w > wall) {
        return none;
    }
    // As `vapour_seen` finds a ball: the share of its curve between the eye and the wall.
    let spread = max(in.own.x, 1e-4);
    let peak = exp(-0.5 * off2 / (spread * spread));
    let u0 = -along / spread;
    let u1 = (wall - along) / spread;
    let share = 0.5 * (puff_erf(u1 * 0.70710678) - puff_erf(u0 * 0.70710678));
    let out = off2 / (s.w * s.w);
    let rim = 1.0 - smoothstep(VAPOUR_RIM, 1.0, out);
    var depth = in.own.y * peak * spread * 2.5066283 * share * rim;
    if (depth < VAPOUR_LEAST) {
        return none;
    }
    let mean = spread * 0.39894228 * (exp(-0.5 * u0 * u0) - exp(-0.5 * u1 * u1)) / max(share, 1e-4);
    let t = clamp(along + mean, 0.02, wall);
    // Its body's strength here: its own, and the others' by how near its middle the view passes.
    let mine = peak * in.own.z * rim;
    let rho = mine + max(in.own.w - in.own.z, 0.0) * mix(peak * rim, 1.0, SMOKE_CARD_ROUND);
    // The noise, as `vapour_worn` reads smoke's.
    let indoor = in.air.w > 0.5;
    let fk = smokes_kind(PUFF_SMOKE);
    let size = max(in.body.w, 0.05);
    let cells = min(fk.cells / size, SMOKES_FINEST);
    let time = frame.wind.w;
    let r = dir * t - in.body.xyz;
    let turn = smokes_cs(time * fk.swirl);
    let spun = vec3<f32>(r.x * turn.x - r.y * turn.y, r.x * turn.y + r.y * turn.x, r.z);
    let q = (spun - vec3<f32>(frame.wind.xy * time * 0.25, time * fk.rise / cells)) * cells;
    let warp = vec3<f32>(vapour_noise_at(q * 0.6 + 3.1) - 0.5, 0.0) * 1.4;
    let n = smoothstep(0.25, 0.75, vapour_noise_at(q + warp).x);
    let toward = select(frame.sun_dir.xyz, vec3<f32>(0.0, 0.0, 1.0), indoor);
    let ahead = smoothstep(0.25, 0.75, vapour_noise_at(q + warp + toward * size * SMOKES_LUMP * 0.5 * cells).x);
    let base = 1.0 - exp(-rho * 2.0);
    let erode = fk.erode * clamp(size / SMOKES_WISP, 0.35, 1.0);
    let dense = smoothstep(0.0, VAPOUR_SMOKE_EDGE, base - erode * (1.0 - n));
    let lump = smoothstep(0.0, SMOKES_EDGE, base - erode * (1.0 - ahead));
    depth *= 1.0 - smoothstep(VAPOUR_RIM, 1.0, out + (0.5 - n) * VAPOUR_RAGGED);
    let tau = depth * dense * fk.thick / max(rho, VAPOUR_SMOKE_THIN);
    // Its light, as `vapour_lit` shades smoke: deeper in its body's shade the further from the light.
    let off = dir * t - s.xyz;
    let l = frame.sun_dir.xyz;
    let mu = dot(dir, l);
    let far = fk.thick * SMOKES_FAR;
    let ts = max(in.sun.w - in.lamps.w * dot(off, l) / spread, 0.0) * far + lump * VAPOUR_SMOKE_LUMP;
    let tu = max(in.sky.w - in.lamps.w * off.z / spread, 0.0) * far
        + lump * select(0.5, 1.0, indoor) * VAPOUR_SMOKE_LUMP;
    let phase = mix(smokes_phase(mu, 0.7), smokes_phase(mu, -0.2), 1.0 - fk.forward);
    let lit = in.sun.rgb * phase * smokes_through(ts) + (in.sky.rgb + in.lamps.rgb) * smokes_through(tu);
    let shows = exp(-tau);
    return vec4<f32>(min((lit + in.air.rgb) * (1.0 - shows), vec3<f32>(HDR_MOST)), shows);
}

// Into the small picture, each card over those before it.
@fragment
fn fs_smoke_card(in: SmokeCardOut) -> @location(0) vec4<f32> {
    return smoke_card_seen(in, vapour_px(in.clip.xy, in.slot));
}

// The small picture's cards laid over the frame's (`vs_vapour`'s rectangle): the four texels round
// a pixel by nearness and by how alike their depth is; at an edge none is like, the likest.
@fragment
fn fs_smoke_cards_laid(in: VapourOut) -> PuffDrawn {
    let size = vapour_size();
    let origin = vapour_origin(in.balls.z);
    let b = vapour_block();
    let edge = vec2<i32>(frame.params.zw) - 1;
    let here = textureLoad(g_depth, vec2<i32>(in.clip.xy), 0);
    let at = (in.clip.xy - 0.5 - f32(b / 2)) / f32(b);
    let base = floor(at);
    let f = at - base;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    var likest = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var least = 1.0e9;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let q = clamp(vec2<i32>(base) + o, vec2<i32>(0), size - 1);
        let gap = abs(textureLoad(g_depth, min(q * b + b / 2, edge), 0) - here);
        let near = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let w = near * exp(-gap / max(here * 0.04, 1e-7));
        let texel = textureLoad(vapour_half, origin + q, 0);
        sum += texel * w;
        weight += w;
        if (gap < least) {
            least = gap;
            likest = texel;
        }
    }
    var c = likest;
    if (weight > 0.02) {
        c = sum / weight;
    }
    var out: PuffDrawn;
    out.colour = c;
    out.reactive = vec4<f32>(clamp((1.0 - c.a) * PUFF_REACTIVE, 0.0, 1.0));
    return out;
}
