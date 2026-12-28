// A Shadow's crown smoke as lit cards (`smoke_cards.rs`), its look on Enhanced and on Volumetric.
//
// A card a ball at the frame's own size, in the crown's place among the translucent: its streams
// are too fine for the small picture. A ball is lit once at its card's corners and bent there as
// `crown_at` bends its stream; a pixel finds its ball's thickness along the view in closed form
// and wears it into strands with one look into the baked noise.

// How far past its reach a ball's card stands, and how deep (over its reach) it thins into what is
// behind it.
const CROWN_CARD_PAST: f32 = 1.1;
const CROWN_CARD_SOFT: f32 = 1.0;

struct CrownCardOut {
    @builtin(position) clip: vec4<f32>,
    // Its middle from the eye, and its reach.
    @location(0) @interpolate(flat) at: vec4<f32>,
    // Its light off it through the air, pre-exposed, and its strength.
    @location(1) @interpolate(flat) lit: vec4<f32>,
    // The air's own light before it, and its age.
    @location(2) @interpolate(flat) air: vec4<f32>,
    // Where its body stands from the eye.
    @location(3) @interpolate(flat) body: vec3<f32>,
}

@vertex
fn vs_crown_card(@builtin(vertex_index) vi: u32, @builtin(instance_index) j: u32) -> CrownCardOut {
    var out: CrownCardOut;
    out.clip = vec4<f32>(0.0, 0.0, -2.0, 1.0);
    let p = particles[j];
    let ball = crown_ball(j);
    let weight = crown_weight(j);
    if (ball.w <= 0.0 || weight <= 0.0) {
        return out;
    }
    let eye = frame.camera.xyz;
    let age = crown_age(j);
    let foot = puff_body(j);
    // Its stream's bend at its height, as `crown_at` finds it.
    let r = ball.xyz - foot;
    let z = (r.z - frame.wind.w * CROWN_RISE) * CROWN_BENDS;
    let bend = vapour_noise_at(vec3<f32>(r.xy * 12.0, z)) - 0.5;
    let here = ball.xyz + vec3<f32>(bend * 2.0 * crown_sway(age), 0.0);
    let dir = normalize(here - eye);
    let indoor = p.cell != 0u;
    let fk = smokes_kind(SMOKES_CROWN);
    let hue = pow(puff_tint(p.flags), vec3<f32>(fk.lift));
    let deep = max(mix(vec3<f32>(luma(hue)), hue, SMOKES_HUE), vec3<f32>(0.0));
    let albedo = mix(vec3<f32>(SMOKES_DARKEST), vec3<f32>(1.0), deep) * fk.albedo;
    // The light, as the march takes it at its mean depth.
    let l = frame.sun_dir.xyz;
    var sun = frame.sun_light.rgb;
    var around = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        around = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    let depth = max(view_depth_at(here), 0.1);
    let on = puff_lamp_px(vec4<f32>(here, 1.0));
    let px = select(frame.params.zw * 0.5, on, on.x >= 0.0);
    var sun_vis = 0.0;
    if (!indoor) {
        sun_vis = smoothstep(-0.05, 0.05, l.z);
        if (has(F_SHADOWS)) {
            sun_vis *= sun_shadow(here, l, depth, px);
        }
    }
    around *= 0.8;
    if (indoor) {
        around = frame.indoor_light.rgb;
    }
    if (has(F_GI)) {
        let b = probe_light(here, vec3<f32>(0.0, 0.0, 1.0), indoor);
        around = mix(around, select(b.rgb, around * 0.5 + b.rgb, indoor), b.a);
    }
    var lamps = vec3<f32>(0.0);
    if (has(F_LAMPS) && !has(F_VAPOUR_DARK)) {
        lamps = lamps_held_open(lamp_light(here, -dir, -dir, 1.0, vec3<f32>(0.0),
                                           G_VOLUME_LIT | select(0u, G_INDOOR, indoor), depth, px, false).diffuse
                                * SMOKES_LAMPS, indoor);
    }
    let mu = dot(dir, l);
    let phase = mix(smokes_phase(mu, 0.7), smokes_phase(mu, -0.2), 1.0 - fk.forward);
    var lit = albedo * (sun * sun_vis * phase + around + lamps);
    var before = vec3<f32>(0.0);
    if (!indoor) {
        if (has(F_ATMOSPHERE)) {
            before = aerial(vec3<f32>(0.0), here, dir);
            lit = aerial(lit, here, dir) - before;
        } else {
            let fog = fog_amount(distance(here.xy, eye.xy));
            lit *= 1.0 - fog;
            before = sky_colour(dir) * fog;
        }
    }
    if (frame.umbrae[0].w > 0.0) {
        lit *= umbra(here);
    }
    out.at = vec4<f32>(here - eye, ball.w);
    out.lit = vec4<f32>(lit * pre_exposure(), weight);
    out.air = vec4<f32>(before * pre_exposure(), age);
    out.body = foot - eye;
    let uv = vec2<f32>(vec2<u32>((0x32u >> vi) & 1u, (0x2Cu >> vi) & 1u));
    out.clip = frame.view_proj * vec4<f32>(mist_card(here, ball.w * CROWN_CARD_PAST, uv), 1.0);
    return out;
}

@fragment
fn fs_crown_card(in: CrownCardOut) -> PuffDrawn {
    var out: PuffDrawn;
    out.colour = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    out.reactive = vec4<f32>(0.0);
    let px = in.clip.xy;
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, 0.5, 1.0);
    let dir = normalize(h.xyz / h.w - frame.camera.xyz);
    let s = in.at;
    let along = dot(s.xyz, dir);
    let inside = 1.0 - (dot(s.xyz, s.xyz) - along * along) / (s.w * s.w);
    if (inside <= 0.0 || along <= 0.0) {
        return out;
    }
    // Its `(1 - s^2)^2` through its whole chord, thinned into the wall behind it.
    let half = sqrt(inside);
    let chord = 1.0666667 * inside * inside * half;
    let soft = clamp((ice_room(px, 0.0) - along + s.w) / (s.w * (1.0 + CROWN_CARD_SOFT)), 0.0, 1.0);
    // Worn into strands the older it is, as `crown_at` wears it.
    let q = dir * along - in.body - vec3<f32>(0.0, 0.0, frame.wind.w * CROWN_RISE);
    let n = vapour_noise_at(vec3<f32>(q.xy * CROWN_CELLS, q.z * CROWN_CELLS * CROWN_STRETCH)).x;
    let ridge = 1.0 - abs(2.0 * n - 1.0);
    let strand = ridge * ridge * ridge * ridge * CROWN_STRANDS.y;
    let worn = mix(CROWN_WORN.x, CROWN_WORN.y, in.air.w);
    let shows = exp(-CROWN_THICK * in.lit.w * chord * soft * mix(1.0, strand, worn));
    out.colour = vec4<f32>(min((in.lit.rgb + in.air.rgb) * (1.0 - shows), vec3<f32>(HDR_MOST)), shows);
    out.reactive = vec4<f32>(clamp((1.0 - shows) * PUFF_REACTIVE, 0.0, 1.0));
    return out;
}
