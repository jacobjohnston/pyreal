// The volumetric clouds (render-hifi's): a layer of air over the eye, its cover read from the
// dats' deck picture laid over the world and drifting with the clock, broken into billows by a
// tiling noise fixed to the world, lit by the sun through itself and by the sky about it. Worked
// out at two thirds of the frame's size into a picture of their own: premultiplied light in scene units, and how much
// of what lies behind them they hide. Each pixel's steps turn over frame by frame, which their
// own history smooths (cloud_resolve.wgsl).

@group(1) @binding(0) var g_depth: texture_depth_2d;
@group(1) @binding(1) var cloud_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(2) var detail: texture_3d<f32>;
@group(1) @binding(3) var wrap_sampler: sampler;
@group(1) @binding(4) var shadow_out: texture_storage_2d<rgba16float, write>;

// How much of their colour they lose at full night (clouds.rs's `NIGHT_GREY`).
const NIGHT_GREY: f32 = 0.6;
// How much of the sky's colour they lose under rain, snow or a storm.
const CLOSED_GREY: f32 = 0.5;

// The clouds' shadow map: the sun through them to each texel of their base round the eye.
@compute @workgroup_size(8, 8)
fn cloud_shadows(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(shadow_out);
    if (any(id.xy >= size)) {
        return;
    }
    let m = air.cloud_shadow;
    // A closed sheet shades all the land alike, without the map (`cloud_shadow`).
    if (m.w <= 0.0 || shut() >= 1.0) {
        textureStore(shadow_out, id.xy, vec4<f32>(1.0));
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let q = m.xy + (vec2<f32>(uv.x, 1.0 - uv.y) * 2.0 - 1.0) * m.z;
    let texel = 2.0 * m.z / f32(size.x);
    textureStore(shadow_out, id.xy, vec4<f32>(sun_through(q, texel)));
}

// How strongly lightning lights the cloud: everywhere at a full flash, blowing the whole sky out for
// a moment, and round where it starts, which outlasts that.
const STRUCK: vec2<f32> = vec2<f32>(14.0, 16.0);
// How much more it lights a night's dark cloud.
const STRUCK_NIGHT: f32 = 5.0;
// How far from there its light falls to about a third, metres.
const STRUCK_REACH: f32 = 650.0;

// The lightning's light on the cloud over render-space `p`.
fn struck_at(p: vec2<f32>) -> f32 {
    if (air.cloud_storm.y <= 0.0) {
        return 0.0;
    }
    let d = distance(p, air.deck_scroll.zw) / STRUCK_REACH;
    return STRUCK.x * air.cloud_storm.y + STRUCK.y / pow(1.0 + d * d, 1.5);
}

// How far an ambience's own sheet is lifted where it turns from its clouds' colour to its sky's, and
// how much brighter than that sky it is there.
const OWN_HOLLOW: vec2<f32> = vec2<f32>(0.05, 1.0);
const OWN_GLOW: f32 = 3.0;

// The colour the ambience the eye stands in gives the cloud last met, `sheeted` of it the sheet's: its
// clouds' own, and in the hollows of its own sheet its sky's.
fn ambience_hue(sheeted: f32) -> vec3<f32> {
    let hollow = smoothstep(OWN_HOLLOW.x, OWN_HOLLOW.y, sheet_lift);
    return mix(frame.ambience_clouds.rgb, frame.ambience_horizon.rgb * OWN_GLOW,
        hollow * sheeted * smoothstep(0.0, 0.5, air.cloud_sheet.z) * f32(frame.ambience_zenith.w > 0.0));
}

@compute @workgroup_size(8, 8)
fn clouds(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(cloud_out);
    if (any(id.xy >= size)) {
        return;
    }
    // Only where the sky shows in the full-size pixels this texel's upsampling reaches.
    let full = vec2<i32>(textureDimensions(g_depth));
    let ratio = vec2<f32>(full) / vec2<f32>(size);
    let base_px = vec2<i32>(vec2<f32>(id.xy) * ratio);
    var open = false;
    for (var dy = -1; dy <= 2; dy++) {
        for (var dx = -1; dx <= 2; dx++) {
            let q = clamp(base_px + vec2<i32>(dx, dy), vec2<i32>(0), full - 1);
            if (textureLoad(g_depth, q, 0) <= 0.0) {
                open = true;
            }
        }
    }
    let up = air.cloud.x;
    if (!open || up <= 0.0) {
        textureStore(cloud_out, id.xy, vec4<f32>(0.0));
        return;
    }
    let px = (vec2<f32>(id.xy) + 0.5) * ratio;
    let ndc = vec2<f32>(px.x / frame.params.z * 2.0 - 1.0, 1.0 - px.y / frame.params.w * 2.0);
    // Without the jitter, as their history is followed without it.
    let d = view_line(ndc + frame.jitter.xy);
    textureStore(cloud_out, id.xy, marched(d, id.xy, air.cloud_march.x, air.cloud_storm.w, 1.0, 1.0));
}

// How brightly the cloud last marched takes a strike's light, as its swells lift its face: the
// march's own shading of it, which the dome keeps beside its picture.
var<private> struck_relief: f32 = 1.0;

// The clouds along the line `d` from the eye, for texel `id` of a picture whose texels span `pixel`
// radians: premultiplied light and cover. `turn` turns its steps' offset over, `more` multiplies its
// steps, and `flash` is how much of the lightning's light it takes.
fn marched(d: vec3<f32>, id: vec2<u32>, pixel: f32, turn: f32, more: f32, flash: f32) -> vec4<f32> {
    let up = air.cloud.x;
    // Rays that never climb into the layer see none; the land covers them.
    if (d.z < -0.01) {
        return vec4<f32>(0.0);
    }
    let mu = max(d.z, 0.0);
    let depth = air.cloud.w;
    let t0 = shell(mu, air.cloud.z);
    let t1 = shell(mu, air.cloud.z + depth);
    // Low down the line runs through tens of kilometres of the layer; the first stretch shows.
    // Straight up it crosses the layer alone, in fewer steps.
    let span = min(t1 - t0, MOST_SPAN);
    // Two decks at once, or the sheet closing under one, take fewer steps: their history smooths
    // them.
    let decks = 1.0 - max(air.cloud_old.z * air.cloud_old.w, shut() * (1.0 - shut()) * 1.2);
    let steps = max(round(up * clamp(sqrt(span / depth) / 3.0, 0.6, 1.0) * decks * more), 4.0);
    let dt = span / steps;
    // Each pixel's own offset into its first step, so the steps do not band, turning over frame
    // by frame (a golden-ratio walk) so their history smooths the grain.
    let ign = fract(52.9829189 * fract(dot(vec2<f32>(id.xy), vec2<f32>(0.06711056, 5.83715e-3))));
    let jitter = fract(ign + 0.618034 * turn);
    let sun = frame.sun_dir.xyz;
    let cos_sun = dot(d, sun);
    // An ambience's own sheet is lit alike all over, wherever the sun stands behind it.
    let phase = mix(mix(hg(cos_sun, 0.5), hg(cos_sun, -0.2), 0.5), 1.0, air.cloud_sheet.z);
    let lit = air.cloud_sun.rgb;
    let ambient = air.cloud_sky.rgb;
    // Far off they take the haze's light, an ambience's own the sky's alone.
    let haze = mix(haze_light(d, 1.0), vec3<f32>(luma(ambient)), air.cloud_sheet.z);
    // The sheet's light is greyer than the broken clouds'.
    let ambient_sheet = mix(ambient, vec3<f32>(luma(ambient)), mix(CLOSED_GREY, 1.0, air.cloud_sheet.z));
    let shade = air.cloud_sun.w;
    let octaves = u32(air.cloud_offset.w);
    let closed = shut();
    // Where the line comes into the layer: a sheet's lightning is seen there, under its swells.
    let enters = frame.camera.xy + d.xy * t0;
    // The clouds' own hue: the deck picture's, read whole from its smallest level, near white.
    var whole = textureSampleLevel(textures[air.deck_info.x], samp_repeat, vec2<f32>(0.5), 16.0).rgb;
    if (air.cloud_old.z > 0.0) {
        let old = textureSampleLevel(textures[air.deck_info.z], samp_repeat, vec2<f32>(0.5), 16.0).rgb;
        whole = mix(whole, old, air.cloud_old.z / (air.cloud_old.z + air.cloud_old.w));
    }
    let tinted = 0.9 * whole / max(max(whole.r, max(whole.g, whole.b)), 1e-3);
    // The night deck's purple greyed: their glow is the night's only purple.
    let albedo = mix(tinted, vec3<f32>(luma(tinted)), NIGHT_GREY * air.cloud_glow.w);
    // The sheet's cloud is slate grey, a storm's dark too, the darker toward its base.
    let slate = vec3<f32>(luma(albedo)) * mix(vec3<f32>(0.9, 0.96, 1.06), vec3<f32>(1.0), air.cloud_sheet.z);
    // Lightning lights the cloud from within, most round where it starts.
    let struck = luma(ambient) * FLASH_HUE * air.cloud_storm.y * flash * mix(1.0, STRUCK_NIGHT, air.cloud_glow.w);
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var relief = 0.0;
    for (var k = 0.0; k < steps; k += 1.0) {
        let t = t0 + (k + jitter) * dt;
        let p = frame.camera.xyz + d * t;
        let z = height_along(mu, t);
        // How wide the pixel's cone is there, and how long the step.
        let footprint = max(t * pixel, dt * 0.25 * (1.0 - mu));
        let solid = sheet(p.xy, z, footprint, octaves);
        let sigma = solid + broken_cloud(p.xy, z, footprint, octaves);
        if (sigma <= 0.0) {
            continue;
        }
        // How much of what is met there is the sheet's, and how far up its own layer it is.
        let sheeted = solid / sigma;
        let h = clamp(mix(up_broken(z), up_sheet(z), sheeted), 0.0, 1.0);
        // The sun through the broken clouds toward it, in three widening steps; through the sheet,
        // all of it over there.
        var tau = 0.0;
        if (sheeted < 1.0) {
            var at = p.xy;
            var az = z;
            for (var j = 0; j < 3; j += 1) {
                let len = 90.0 * pow(3.0, f32(j));
                at = at + sun.xy * len;
                az = az + sun.z * len;
                if (az > air.cloud.z + depth || az < air.cloud.z) {
                    break;
                }
                tau += broken_cloud(at, az, max(footprint, len * 0.5), 0u) * len;
            }
        }
        tau = mix(tau, SHEET_TAU * closed * closed * closed * (1.0 - h) / max(sun.z, 0.1), sheeted);
        // Light scattered many times keeps more of the sun than the beam alone.
        let beam = max(exp(-tau), 0.6 * exp(-0.2 * tau));
        // The dark rim a cloud's thin edge shows away from the sun, its lit rim toward it.
        let powder = 1.0 - 0.6 * exp(-2.0 * sigma * 60.0);
        let direct = lit * beam * phase * powder;
        // The sky lights a cloud's top more than its base.
        let sky = mix(ambient, ambient_sheet, sheeted) * mix(1.0 - 0.3 * shade, 1.0 + 0.2 * shade, h);
        // It darkens as it thickens: its first patches are as pale as any cloud.
        let dark = mix(1.0, mix(0.25, 0.6, h), mix(overcast(), air.cloud_storm.x * closed * closed, sheeted));
        let own = mix(albedo, slate, sheeted);
        // Far off the clouds take the haze's light, as the land does.
        let lifted = mix(1.0, 0.7 + h, sheeted);
        let step_light = mix((direct + sky) * own * dark + struck * struck_at(mix(p.xy, enters, sheeted)) * lifted + air.cloud_glow.rgb, haze, 1.0 - exp(-t / air.cloud_march.y));
        let a = 1.0 - exp(-sigma * dt);
        light += transmittance * a * step_light * ambience_hue(sheeted);
        relief += transmittance * a * lifted;
        transmittance *= 1.0 - a;
        if (transmittance < 0.01) {
            break;
        }
    }
    struck_relief = select(1.0, relief / (1.0 - transmittance), transmittance < 0.999);
    // Nor does the sun's disc come through it.
    transmittance = max(transmittance - 0.02 * air.cloud_sheet.z, 0.0);
    // They reach down to the horizon, and show as much as the dats' hours show their deck.
    let low = smoothstep(-0.01, 0.0, d.z) * clamp(air.deck.y, 0.0, 1.0);
    return vec4<f32>(light * low, (1.0 - transmittance) * low);
}
