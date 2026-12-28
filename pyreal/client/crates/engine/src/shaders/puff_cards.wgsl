// Soft vapour as cards (`puff_cards.rs`): steam, in place of the sum's look (`vapour.wgsl`).
//
// A card a ball, drawn into the sum's small picture and laid over one another by blending. A
// pixel of a card is its ball's thickness along the view up to what is behind it, in closed form,
// worn by one look into the baked noise and lit by its column of the balls' table: no loop, a look
// at the depth and one at the noise.

// How much of its body's other balls' strength at its middle a card counts as its own.
const PUFF_CARD_CROWD: f32 = 0.7;
// The share of its body's mean light a card shows in place of its own: the sum lays overlapping
// balls over one another softly, each showing through the next, where cards are blended one after
// another.
const PUFF_CARD_SHARED: f32 = 0.85;
// How thick a wide veil in a room is beside the sum's (a vent's steam in a hive hall), and the
// reaches, metres, between which a ball counts as one: the sum kept the 24 thickest balls a pixel,
// and a hall's haze and gas crowded a vent's thin veils out.
const PUFF_CARD_ROOM: f32 = 0.5;
const PUFF_CARD_VEIL: vec2<f32> = vec2<f32>(1.5, 3.0);

struct PuffCardOut {
    @builtin(position) clip: vec4<f32>,
    // Its middle from the eye and its reach; its spread across and up, how thick it is a metre
    // at its middle and its strength (the table's rows 4 and 5).
    @location(0) @interpolate(flat) ball: vec4<f32>,
    @location(1) @interpolate(flat) own: vec4<f32>,
    // The sun's, the sky's and the lamps' light on it (rows 0 to 2).
    @location(2) @interpolate(flat) sun: vec4<f32>,
    @location(3) @interpolate(flat) sky: vec4<f32>,
    @location(4) @interpolate(flat) lamps: vec4<f32>,
    // Where its body stands, and its noise's scale.
    @location(5) @interpolate(flat) foot: vec4<f32>,
    // Its colour, and how much of it glows.
    @location(6) @interpolate(flat) tint: vec4<f32>,
    // The air's own light before it, and how strong its body's other balls are at its middle.
    @location(7) @interpolate(flat) air: vec4<f32>,
    // How much of its light the air lets through, and its body's mean shade from the lamps.
    @location(8) @interpolate(flat) through: vec4<f32>,
    // Its body's mean shades from the sun (three) and the sky.
    @location(9) @interpolate(flat) shade: vec4<f32>,
}

// The card of the ball in column `c`: the rectangle round its outline, the whole slot when the
// eye is in it.
@vertex
fn vs_puff_card(@builtin(vertex_index) vi: u32, @builtin(instance_index) c: u32) -> PuffCardOut {
    let ball_of = vapour_of(c);
    let ball = vapour_row(c, 4);
    let own = vapour_row(c, 5);
    let body = vapour_row(c, 7);
    let eye = frame.camera.xyz;
    let centre = eye + ball.xyz;
    var lo = vec2<f32>(1e9);
    var hi = vec2<f32>(-1e9);
    if (ball.w > 0.0 && !puff_outline(vec4<f32>(centre, ball.w), &lo, &hi)) {
        lo = vec2<f32>(-1.0);
        hi = vec2<f32>(1.0);
    }
    lo = max(lo, vec2<f32>(-1.0));
    hi = min(hi, vec2<f32>(1.0));
    // Its body's columns: the map lists them together, in the order they are blended.
    var start = c;
    for (var k = 0u; k < min(ball_of.z, 96u) && start > 0u; k++) {
        if (vapour_of(start - 1u).x != ball_of.x) {
            break;
        }
        start -= 1u;
    }
    // Its body's other balls at its middle (deep in the body the noise wears it less), and how
    // much of the sun's, the sky's and the lamps' light the body's balls let through on the whole
    // (`fs_puff_card`'s five shades).
    var crowd = 0.0;
    var shade = vec4<f32>(0.0);
    var shade_lamps = 0.0;
    var strength = 0.0;
    for (var k = 0u; k < min(ball_of.z, 96u); k++) {
        let other = vapour_row(start + k, 4);
        let theirs = vapour_row(start + k, 5);
        let to_sun = vapour_row(start + k, 0).w * STEAM_SHADE_SHARE;
        let to_sky = vapour_row(start + k, 1).w * STEAM_SHADE_SHARE;
        shade += vec4<f32>(exp(-to_sun), exp(-to_sun * 0.25), exp(-to_sun * 0.08), exp(-to_sky * 0.6)) * theirs.w;
        shade_lamps += exp(-to_sky * 0.3) * theirs.w;
        strength += theirs.w;
        if (start + k != c) {
            let d = other.xyz - ball.xyz;
            crowd += theirs.w * exp(-0.5 * dot(d, d) / max(theirs.x * theirs.x, 1e-6));
        }
    }
    shade /= max(strength, 1e-4);
    shade_lamps /= max(strength, 1e-4);
    // The air before it, once a ball.
    var air_light = vec3<f32>(0.0);
    var passes = vec3<f32>(1.0);
    if (body.w < 0.5) {
        let dir = normalize(ball.xyz + vec3<f32>(0.0, 0.0, 1e-5));
        if (has(F_ATMOSPHERE)) {
            air_light = aerial(vec3<f32>(0.0), centre, dir);
            passes = aerial(vec3<f32>(1.0), centre, dir) - air_light;
        } else {
            let fog = fog_amount(length(ball.xy));
            air_light = sky_colour(dir) * fog;
            passes = vec3<f32>(1.0 - fog);
        }
    }
    if (frame.umbrae[0].w > 0.0) {
        passes *= umbra(centre);
    }
    var out: PuffCardOut;
    out.ball = ball;
    let veil = smoothstep(PUFF_CARD_VEIL.x, PUFF_CARD_VEIL.y, ball.w) * step(0.5, body.w);
    out.own = vec4<f32>(own.xy, own.z * mix(1.0, PUFF_CARD_ROOM, veil), own.w);
    out.sun = vapour_row(c, 0);
    out.sky = vapour_row(c, 1);
    out.shade = shade;
    out.lamps = vapour_row(c, 2);
    out.foot = vec4<f32>(puff_body(ball_of.x), body.x);
    out.tint = vapour_row(c, 3);
    out.air = vec4<f32>(air_light, crowd);
    out.through = vec4<f32>(passes, shade_lamps);
    out.clip = vec4<f32>(mix(lo, hi, vec2<f32>(vec2<u32>((0x32u >> vi) & 1u, (0x2Cu >> vi) & 1u))), 0.5, 1.0);
    if (hi.x <= lo.x || hi.y <= lo.y) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

// A card's pixel: its light, pre-exposed and premultiplied, and how much of what is behind it
// shows (blended over the slot's so far).
@fragment
fn fs_puff_card(in: PuffCardOut) -> @location(0) vec4<f32> {
    let none = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    // The slot's pixel as the frame's: its block's middle (`vapour_px`).
    let size = vec2<f32>(vapour_size());
    let block = vapour_block();
    let texel = floor(in.clip.xy - floor(in.clip.xy / size) * size);
    let px = min(texel * f32(block) + f32(block / 2) + 0.5, frame.params.zw - 0.5);
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, 0.5, 1.0);
    let eye = frame.camera.xyz;
    let dir = normalize(h.xyz / h.w - eye);
    let s = in.ball;
    let b0 = -dot(s.xyz, dir);
    let off2 = dot(s.xyz, s.xyz) - b0 * b0;
    if (off2 > s.w * s.w || b0 > s.w) {
        return none;
    }
    let wall = ice_room(px, 0.0);
    if (-b0 > wall + s.w) {
        return none;
    }
    // A Gaussian squashed along the height, crossed by the view (`vapour_seen`'s, for one ball).
    let squash = vec3<f32>(1.0, 1.0, in.own.x / max(in.own.y, 1e-4)) / max(in.own.x, 1e-4);
    let oo = -s.xyz * squash;
    let dd = dir * squash;
    let a = dot(dd, dd);
    let b = dot(oo, dd) / a;
    let spread = inverseSqrt(a);
    let peak = exp(-0.5 * max(dot(oo, oo) - b * b * a, 0.0));
    let u0 = b / spread;
    let u1 = (wall + b) / spread;
    let share = 0.5 * (puff_erf(u1 * 0.70710678) - puff_erf(u0 * 0.70710678));
    let rim = 1.0 - smoothstep(0.55, 1.0, off2 / (s.w * s.w));
    let depth = in.own.z * peak * spread * 2.5066283 * share * rim;
    if (depth < VAPOUR_LEAST) {
        return none;
    }
    let mean = spread * 0.39894228 * (exp(-0.5 * u0 * u0) - exp(-0.5 * u1 * u1)) / max(share, 1e-4);
    let t = clamp(-b + mean, 0.02, wall);
    // Worn by the noise where its body is thin (`vapour_worn`'s steam, one look).
    let rho = peak * rim * in.own.w + PUFF_CARD_CROWD * in.air.w * mix(1.0, peak * rim, 0.5);
    let time = frame.wind.w;
    var q = (eye + dir * t - in.foot.xyz - vec3<f32>(frame.wind.xy * 0.25, STEAM_RISE) * time) / in.foot.w * STEAM_CELLS;
    q.z -= time * STEAM_CHURN;
    let looked = vapour_noise_at(q);
    let n = clamp((looked.x - 0.5) * VAPOUR_SWING.x + 0.5, 0.0, 1.0);
    let left = 1.0 - (1.0 - n) * STEAM_EROSION / max(rho, 1e-4);
    let keep = 0.5 * (left + sqrt(left * left + VAPOUR_KEPT * VAPOUR_KEPT)) * mix(0.6, 1.4, n);
    // Its lobes by the noise's other octaves, in place of a second look toward the sun.
    let fold = clamp(1.0 + (n - clamp((looked.y - 0.5) * 2.2 + 0.5, 0.0, 1.0)) * STEAM_FOLD * 0.5 * min(rho, 1.5), 0.55, 1.4);
    let shows = exp(-depth * keep);
    // Lit as the sum lights steam (`vapour_lit`): deeper in its own shade the further from the light.
    let off = dir * t - s.xyz;
    let l = frame.sun_dir.xyz;
    let mu = dot(dir, l);
    let sun_depth = max(in.sun.w - in.lamps.w * dot(off, l) / max(spread, 1e-3), 0.0) * STEAM_SHADE_SHARE;
    let over_depth = max(in.sky.w - in.lamps.w * off.z / max(spread, 1e-3), 0.0) * STEAM_SHADE_SHARE;
    let g1 = 1.0 + 0.3025 - 1.1 * mu;
    let g2 = 1.0 + 0.0625 + 0.5 * mu;
    let phase = mix(0.6975 / (g1 * sqrt(g1)), 0.9375 / (g2 * sqrt(g2)), 0.35);
    let own = 1.0 - PUFF_CARD_SHARED;
    let sun_a = exp(-sun_depth) * own + in.shade.x * PUFF_CARD_SHARED;
    let sun_b = exp(-sun_depth * 0.25) * own + in.shade.y * PUFF_CARD_SHARED;
    let sun_c = exp(-sun_depth * 0.08) * own + in.shade.z * PUFF_CARD_SHARED;
    let sky_a = exp(-over_depth * 0.6) * own + in.shade.w * PUFF_CARD_SHARED;
    let lamp_a = exp(-over_depth * 0.3) * own + in.through.w * PUFF_CARD_SHARED;
    let sunlit = (sun_a * phase + 0.6 * sun_b * mix(1.0, phase, 0.5)) * fold + 0.3 * sun_c;
    let skylit = mix(0.2, 1.0, sky_a) * mix(1.0, fold, 0.5);
    let falls = in.sun.rgb * sunlit + in.sky.rgb * skylit + in.lamps.rgb * mix(0.4, 1.0, lamp_a);
    let lit = falls * in.tint.rgb * STEAM_ALBEDO + in.tint.rgb * glow_of(vec3<f32>(1.0), in.tint.w) * skylit * 1.5;
    let seen = (lit * in.through.rgb + in.air.rgb) * pre_exposure();
    return vec4<f32>(min(seen, vec3<f32>(HDR_MOST)) * (1.0 - shows), shows);
}
