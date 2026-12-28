// An acid cloud the Enhanced way (`acid_cards.rs`): `puffs.wgsl`'s
// acid without its march. A card a ball, and a second for its drop. A card finds how strong its
// body is round it and what lights it once, in its corners; a pixel crosses its one ball in
// closed form, wears it by one look into the baked noise where its body is thin, and glows as
// the march's acid does, with its bubbles' rings and the shimmer at its edge. The cards are laid
// over one another among the sorted translucent draws.

// How much of the strength of the body round a ball keeps its edge from the noise.
const ACID_CARD_CROWD: f32 = 0.9;
// How far its one look into the noise swings, and the least of the body it leaves at its edge and
// deep in it: a card's one look stands for the march's many, which never wear a hole through.
const ACID_CARD_WEAR: vec3<f32> = vec3<f32>(2.0, 0.25, 0.6);
// How fast its body's strength falls away on the side its body does not lie, a spread of its own.
const ACID_CARD_LEAN: f32 = 1.2;
// The most of a ball's depth, metres, its bubbles' skins and its shimmer are bright for: one look
// finds one layer of them.
const ACID_CARD_SKIN: f32 = 0.3;
// How bright a bubble's skin is beside the march's, which thin steps draw fainter.
const ACID_CARD_BUBBLES: f32 = 0.3;
// The share of the sun and of the sky a ball takes, without the march's shade through the body.
const ACID_CARD_SHADE: vec2<f32> = vec2<f32>(0.6, 0.7);
// How thick a crossing must be to be drawn.
const ACID_CARD_LEAST: f32 = 0.002;

struct AcidCardOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // The ball (or its drop): centre and reach.
    @location(1) @interpolate(flat) ball: vec4<f32>,
    // Its spread, its thickness a metre at its heart, its strength, and its body's strength round
    // it (a drop: how far it shows, negated).
    @location(2) @interpolate(flat) own: vec4<f32>,
    // The light it gives back, and the shade it stands in.
    @location(3) @interpolate(flat) light: vec4<f32>,
    // The air's light before it and how much of its own comes through.
    @location(4) @interpolate(flat) air: vec4<f32>,
    // Where its body stands and how large its noise is laid.
    @location(5) @interpolate(flat) body: vec4<f32>,
    // Which way the body round it lies, a unit long where it all lies one way.
    @location(6) @interpolate(flat) lean: vec3<f32>,
}

@vertex
fn vs_acid_card(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> AcidCardOut {
    let p = particles[i];
    let first = p.material & 0x7FFFu;
    let count = puff_count(first, (p.material >> 15u) & 0xFFu);
    let eye = frame.camera.xyz;
    let drop = vi >= 6u;
    let w = puff_weight(i);
    var b = puff_ball(i);
    var s = b.w * PUFF_SPREAD;
    var thick = min(w * ACID_THICKNESS / max(s * 2.5066283, 1e-5), ACID_DENSEST);
    var crowd = 0.0;
    var lean = vec3<f32>(0.0);
    var shown = i < first + count && w > 0.0 && b.w > 0.0;
    if (drop) {
        let d = puff_drop(i, 0u);
        shown = shown && d.w >= 0.0;
        let fade = smoothstep(0.0, 0.1, d.w) * (1.0 - smoothstep(0.85, 1.0, d.w));
        s = ACID_DROP * (1.0 + 1.2 * max(d.w, 0.0));
        b = vec4<f32>(d.xyz, s * 3.0);
        thick = fade * ACID_DROP_THICKNESS / (ACID_DROP * 2.5066283);
        crowd = -fade;
    } else {
        // The strength of the body's other balls at its middle.
        for (var k = 0u; k < count; k++) {
            let j = first + k;
            let c = puff_ball(j);
            let sj = max(c.w * PUFF_SPREAD, 1e-4);
            let to = c.xyz - b.xyz;
            let near = select(puff_weight(j) * ACID_STRENGTH * exp(-dot(to, to) / (2.0 * sj * sj)), 0.0, j == i);
            crowd += near;
            lean += to * near;
        }
        // As long as the body is lopsided round it: nothing where it lies all round.
        lean = lean / max(crowd * s, 1e-4);
        lean = lean / max(length(lean), 1.0);
    }
    // What lights it, once.
    let indoor = p.cell != 0u;
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    let to_ball = b.xyz - eye;
    let dist = max(length(to_ball), 1e-3);
    let fwd = to_ball / dist;
    var sun_vis = 0.0;
    if (indoor) {
        sky = frame.indoor_light.rgb;
    } else {
        sun_vis = 1.0;
        if (has(F_SHADOWS) && shown) {
            let at = frame.view_proj * vec4<f32>(b.xyz, 1.0);
            let px = (at.xy / max(at.w, 1e-4) * vec2<f32>(0.5, -0.5) + 0.5) * frame.params.zw;
            sun_vis = sun_shadow(b.xyz, frame.sun_dir.xyz, max(view_depth_at(b.xyz), 0.1), px);
        }
    }
    // Half of the sun scattered on forward, half every way (`puff_seen`'s).
    let g = 0.35;
    let lobe = 1.0 + g * g - 2.0 * g * dot(fwd, frame.sun_dir.xyz);
    let phase = mix(1.0, (1.0 - g * g) / (lobe * sqrt(lobe)), 0.5);
    let sun_in = sun * sun_vis * phase * smoothstep(-0.1, 0.1, frame.sun_dir.z);
    var shade = 1.0;
    if (frame.umbrae[0].w > 0.0) {
        shade = umbra(b.xyz);
    }
    var air = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if (!indoor) {
        if (has(F_ATMOSPHERE)) {
            let air_light = aerial(vec3<f32>(0.0), b.xyz, fwd);
            air = vec4<f32>(air_light, (aerial(vec3<f32>(1.0), b.xyz, fwd) - air_light).g);
        } else {
            let fog = fog_amount(distance(b.xy, eye.xy));
            air = vec4<f32>(sky_colour(fwd) * fog, 1.0 - fog);
        }
    }
    // On its near side, wide enough to cover its outline (as `vs_blob`); the whole frame where the
    // eye stands in it.
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
                                      vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let q = corners[vi % 6u];
    var out: AcidCardOut;
    if (dist <= b.w * 1.05) {
        out.clip = vec4<f32>(q, 0.5, 1.0);
        let h = frame.inv_view_proj * out.clip;
        out.world = h.xyz / h.w;
    } else {
        let right = normalize(cross(fwd, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 0.0, 0.0));
        let up = cross(right, fwd);
        let front = max(dist - b.w, 0.05);
        let half = b.w * dist / sqrt(max(dist * dist - b.w * b.w, 1e-4)) * front / dist * 1.05;
        out.world = eye + fwd * front + (right * q.x + up * q.y) * half;
        out.clip = frame.view_proj * vec4<f32>(out.world, 1.0);
    }
    out.ball = b;
    out.own = vec4<f32>(s, thick, w * ACID_STRENGTH, crowd);
    out.light = vec4<f32>(ACID_ALBEDO * (sun_in * ACID_CARD_SHADE.x + sky * ACID_CARD_SHADE.y), shade);
    out.air = air;
    out.body = vec4<f32>(puff_body(first), puff_body_of(first).x);
    out.lean = lean;
    if (!shown) {
        out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    }
    return out;
}

// One bubble a cell at `at` (bubble cells), wholly inside its cell: the glow of its skin as it
// swells and bursts (`acid_shape`'s, looked for in one cell).
fn acid_card_bubble(at: vec3<f32>, time: f32) -> f32 {
    let cell = floor(at);
    let h = smoke_hash(cell);
    if (h > ACID_BUBBLES) {
        return 0.0;
    }
    let middle = vec3<f32>(smoke_hash(cell + 7.1), smoke_hash(cell + 13.7), smoke_hash(cell + 29.3)) * 0.28 + 0.36;
    let life = fract(time * ACID_BUBBLE_RATE + h * 9.7);
    let r = 0.36 * smoothstep(0.0, 1.0, life);
    let d = length(at - cell - middle);
    let pop = 1.0 - smoothstep(0.85, 1.0, life);
    return exp(-squared((d - r) / 0.05)) * pop * smoothstep(0.2, 0.5, life);
}

@fragment
fn fs_acid_card(in: AcidCardOut) -> PuffDrawn {
    var out: PuffDrawn;
    out.colour = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    out.reactive = vec4<f32>(0.0);
    let eye = frame.camera.xyz;
    let dir = normalize(in.world - eye);
    let behind = ice_room(in.clip.xy, 0.0);
    // The ball's thickness along the view, up to what is behind it: a Gaussian's, in closed form.
    let o = in.ball.xyz - eye;
    let along = dot(o, dir);
    let off2 = max(dot(o, o) - along * along, 0.0);
    let r2 = in.ball.w * in.ball.w;
    let s = in.own.x;
    let k = 1.0 / (s * 1.4142136);
    let share = 0.5 * (puff_erf((behind - along) * k) + puff_erf(along * k));
    let heart = exp(-off2 / (2.0 * s * s)) * (1.0 - smoothstep(0.5, 1.0, off2 / r2));
    let run = s * 2.5066283 * heart * share;
    if (off2 >= r2 || in.own.y * run < ACID_CARD_LEAST) {
        return out;
    }
    let pre = pre_exposure();
    var light = vec3<f32>(0.0);
    var through = 1.0;
    if (in.own.w < 0.0) {
        // A drop: a bead of the acid's hottest glow.
        through = exp(-in.own.y * run);
        light = (1.0 - through) * in.light.rgb + glow_of(ACID_HEART, -in.own.w * ACID_DROP_GLOW) * run;
    } else {
        let time = frame.wind.w;
        let at = eye + dir * clamp(along, 0.02, behind);
        let x = (at - in.body.xyz) / in.body.w;
        // Its body is stronger on the side it lies, weaker on the other.
        let side = exp(clamp(dot(at - in.ball.xyz, in.lean) / s, -2.0, 2.0) * ACID_CARD_LEAN);
        let rho = heart * (in.own.z + ACID_CARD_CROWD * in.own.w * side);
        // Its churn: the baked noise, rolled as the march's is, eaten away the thinner the body.
        var q = x * ACID_CHURN_SCALE;
        q.z += time * (ACID_FALL + ACID_BOIL);
        q += vec3<f32>(sin(q.z * 1.3 + time * 0.7), cos(q.x * 1.1 - time * 0.6), 0.0) * 0.4;
        let n = vapour_noise_at(q);
        // The march looks into the noise all the way through a ball, which evens it out the more
        // cells of it the ball is deep: one look swings as much less.
        let even = inverseSqrt(max(2.0 * s * ACID_CHURN_SCALE / in.body.w, 1.0));
        let billow = clamp((n.x - 0.5) * ACID_CARD_WEAR.x * even + 0.5, 0.0, 1.0);
        let least = mix(ACID_CARD_WEAR.y, ACID_CARD_WEAR.z, smoothstep(0.6, 1.6, rho));
        let keep = clamp(billow * 1.6 + least - (1.0 - min(rho, 1.0)) * 1.7, 0.0, 1.0);
        let ridge = max(1.0 - abs(2.0 * n.y - 1.0), 0.0);
        let hot = 0.3 + 0.6 * billow + 0.9 * squared(squared(ridge)) * ridge * billow;
        // Bubbles rising through its heart, on a body small enough to show them.
        var skin = 0.0;
        if (rho > 0.5 && keep > 0.0 && in.body.w < 2.0) {
            var bubbles = x * ACID_BUBBLE_SCALE;
            bubbles.z -= time * ACID_BUBBLE_RISE * ACID_BUBBLE_SCALE * 0.6;
            skin = acid_card_bubble(bubbles, time) * smoothstep(0.5, 0.9, rho);
        }
        // Threads shimmering over its thin edge.
        let edge = smoothstep(0.02, 0.12, rho * keep) * (1.0 - smoothstep(0.2, 0.55, rho));
        var thread = 0.0;
        if (edge > 0.0) {
            let flow = time * ACID_SHIMMER_SPEED;
            let c = vapour_noise_at(x * ACID_SHIMMER_SCALE + vec3<f32>(flow, -flow * 0.7, flow * 0.5));
            let strand = max(1.0 - abs(c.x + c.y - 1.0), 0.0);
            let strand4 = squared(squared(strand));
            thread = strand4 * strand4 * strand4;
        }
        through = exp(-in.own.y * run * keep);
        let fold = mix(1.0, mix(0.45, 1.25, clamp((hot - 0.3) / 0.6, 0.0, 1.0)), even);
        let heat = clamp(smoothstep(0.1, 1.1, rho) * hot, 0.0, 1.0);
        let glow = glow_of(mix(ACID_EDGE, ACID_HEART, heat), mix(ACID_GLOW.x, ACID_GLOW.y, heat)) * fold;
        let own = glow_of(ACID_HEART, ACID_BUBBLE_GLOW * ACID_CARD_BUBBLES) * skin * keep
            + glow_of(mix(ACID_EDGE, ACID_HEART, 0.5), ACID_SHIMMER) * thread * edge;
        light = (1.0 - through) * (in.light.rgb * fold + glow) + min(run, ACID_CARD_SKIN) * rho * own;
    }
    // Seen through the air, in its shade.
    light = (light * in.air.w * in.light.w + in.air.rgb * (1.0 - through)) * pre;
    out.colour = vec4<f32>(min(light, vec3<f32>(HDR_MOST)), through);
    out.reactive = vec4<f32>(clamp((1.0 - through) * PUFF_REACTIVE, 0.0, 1.0));
    return out;
}
