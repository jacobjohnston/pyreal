// Waterfalls (`falls::frame_falls`). A sheet is a strip of rows down the path its lip's water
// takes: from the pool above where it stops short of the edge, thrown off the edge and pulled
// down until it lands, then down the slope to the pool, each row a quad between two lips. Its water streams down it in ropes
// of noise moving at the water's own speed, glassy and clear at the lip, whitening as it falls,
// thinning into torn streaks at its sides and breaking up where it lands. Foam spreads over the
// pool from where it lands, a low bank of mist billows along its foot, and soft puffs of mist roll
// up from there, each swelling and fading
// over a few seconds. All of it is lit as the translucent world is.

struct Fall {
    // A sheet's row: its top corners (w how far along the run, metres) and its bottom ones (w
    // seconds fallen there). Foam: a and b where its ends' water lands, c and d which way that
    // water runs. Mist: a its puff's foot (w its radius), c which way the water runs.
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
    // A sheet's row: seconds fallen at its top corners, and the share of its fall at its top and
    // bottom.
    times: vec4<f32>,
    // The run's length, a card's half width (foam: its reach; mist: its radius), and a seed.
    more: vec4<f32>,
    // Bank: a and b its ends out from where the water lands (w how far along the run), c and d
    // which way that water runs and (z) how tall it stands there.
    // x its kind (0 foam, 1 sheet, 2 mist, 3 bank, 4 haze); y 1 in a room, 2 a sheet starting under the pool above
    // the lip; z the wrapped clock and w how strongly
    // the sun makes a bow in the spray (f32 bits).
    kind: vec4<u32>,
}

@group(3) @binding(15) var<storage, read> falls: array<Fall>;

// The water's white, where the air churns into it (its clear water is its pool's colour).
const FALL_WHITE: vec3<f32> = vec3<f32>(0.7, 0.8, 0.86);
// How far down its fall (a share of it) the water turns white, and how torn that edge is.
const FALL_WHITENS: vec2<f32> = vec2<f32>(0.18, 0.8);
// How much of what is behind it clear water and white water hide.
const FALL_CLEAR: f32 = 0.55;
const FALL_SOLID: f32 = 0.96;
// How deep the water is (`falls::THICK`), the most of it a view crosses, metres, how much deeper
// its churned body reads than its sheet is, the farthest it bends what is behind it, a share of
// the screen, and how white it is before its white water hides the clear wholly.
const FALL_THICK: f32 = 2.0;
const FALL_DEEPEST: f32 = 5.0;
const FALL_BODY: f32 = 2.0;
const FALL_BEND: f32 = 0.04;
const FALL_FROTHS: f32 = 0.6;
// The slant past which a sheet seen from its side thickens no more (the cosine).
const FALL_SIDE_FACING: f32 = 0.15;
// How wide its frayed sides are, metres, and over how deep it fades into what is behind it.
const FALL_FRAY: f32 = 4.0;
const FALL_SOFT: f32 = 0.3;
// Its ropes' size across, cycles a metre, and along, cycles a second of fall.
const FALL_ROPES: vec2<f32> = vec2<f32>(0.45, 1.6);
// Foam: how strong at its heart, and how fast it spreads, metres a second.
const FALL_FOAM_STRENGTH: f32 = 0.85;
const FALL_FOAM_SPREAD: f32 = 1.3;
// How far it reaches back behind where the water lands, a share of its reach.
const FALL_FOAM_BACK: f32 = 0.3;
// Over how deep it fades into the rock and ground it runs into, metres.
const FALL_FOAM_SOFT: f32 = 1.2;
// How far over the water's level it lies, metres, over the waves.
const FALL_FOAM_LIFT: f32 = 0.3;
// Mist: a puff's life, seconds; how much it hides at its heart; how far it rises and swells.
const FALL_MIST_LIFE: f32 = 5.0;
const FALL_MIST_OPACITY: f32 = 0.5;
const FALL_MIST_RISE: f32 = 0.9;
const FALL_MIST_ALBEDO: vec3<f32> = vec3<f32>(0.92, 0.95, 0.97);
// The haze over the mist: a puff's life, seconds, and how much it hides at its heart.
const FALL_HAZE_LIFE: f32 = 9.0;
const FALL_HAZE_OPACITY: f32 = 0.22;
// The bank of mist along a fall's foot: how much it hides at its heart, and over how deep it
// fades into the pool and the ground it lies on.
const FALL_BANK_OPACITY: f32 = 0.8;
const FALL_BANK_SOFT: f32 = 1.5;
// Over how deep a sheet's foot fades into what it falls into.
const FALL_FOOT_SOFT: f32 = 1.5;
// The spray's rainbow: the angles from the point opposite the sun its violet and red edges lie
// at, degrees, and how bright it is beside the sunlit mist.
const FALL_BOW_ANGLES: vec2<f32> = vec2<f32>(39.8, 43.0);
const FALL_BOW_GAIN: f32 = 1.5;

struct FallOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // A sheet: metres along its run, seconds fallen. Foam: metres along, metres out from where it
    // lands. Mist: across its card, -1 to 1.
    @location(1) at: vec2<f32>,
    // A sheet: the share of its fall; mist: its life's fade.
    @location(2) share: f32,
    @location(3) normal: vec3<f32>,
    @location(4) @interpolate(flat) index: u32,
}

fn fall_hash(c: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(c.x) * 0x8da6b343u) ^ (bitcast<u32>(c.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h ^= h >> 12u;
    return f32(h & 0xFFFFFFu) / 16777215.0;
}

fn fall_noise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(mix(fall_hash(i), fall_hash(i + vec2<i32>(1, 0)), s.x),
               mix(fall_hash(i + vec2<i32>(0, 1)), fall_hash(i + vec2<i32>(1, 1)), s.x), s.y);
}

fn fall_fbm(p: vec2<f32>) -> f32 {
    return fall_noise(p) * 0.55 + fall_noise(p * 2.03 + 17.0) * 0.3 + fall_noise(p * 4.11 + 41.0) * 0.15;
}

fn fall_clock(f: Fall) -> f32 {
    return bitcast<f32>(f.kind.z);
}

// The rainbow's colour seen along `dir` with the sun toward `sun`, its strength `bow`: violet on
// its inner edge to red on its outer, soft at both.
fn fall_bow(dir: vec3<f32>, sun: vec3<f32>, bow: f32) -> vec3<f32> {
    if (bow <= 0.0) {
        return vec3<f32>(0.0);
    }
    let angle = degrees(acos(clamp(dot(dir, -sun), -1.0, 1.0)));
    let x = (angle - FALL_BOW_ANGLES.x) / (FALL_BOW_ANGLES.y - FALL_BOW_ANGLES.x);
    if (x <= 0.0 || x >= 1.0) {
        return vec3<f32>(0.0);
    }
    let hue = 0.75 * (1.0 - x);
    let rgb = clamp(abs(fract(vec3<f32>(hue) + vec3<f32>(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0,
                    vec3<f32>(0.0), vec3<f32>(1.0));
    return rgb * sin(3.14159 * x) * bow;
}

// The two ways packed in `packed`, folded onto an octahedron (`falls::pack_facing`), each in a
// column.
fn end_facing(packed: f32) -> mat2x3<f32> {
    let p = u32(round(packed));
    return mat2x3<f32>(unfold(p >> 12u), unfold(p));
}

fn unfold(p: u32) -> vec3<f32> {
    let f = vec2<f32>(vec2<u32>(p >> 6u, p) & vec2<u32>(63u)) / 31.5 - 1.0;
    var n = vec3<f32>(f, 1.0 - abs(f.x) - abs(f.y));
    let t = max(-n.z, 0.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}

@vertex
fn vs_fall(@builtin(vertex_index) vi: u32, @builtin(instance_index) i: u32) -> FallOut {
    let f = falls[i];
    let c = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
                                vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0))[vi % 6u];
    var out: FallOut;
    out.index = i;
    out.share = 0.0;
    var world: vec3<f32>;
    if (f.kind.x == 1u) {
        world = mix(mix(f.a.xyz, f.b.xyz, c.x), mix(f.c.xyz, f.d.xyz, c.x), c.y);
        out.normal = normalize(cross(f.b.xyz - f.a.xyz, mix(f.c.xyz - f.a.xyz, f.d.xyz - f.b.xyz, 0.5)));
        var top = mix(f.times.x, f.times.y, c.x);
        // A sheet faces as its path does at its rows, so it shades smooth down its fall.
        if ((f.kind.y & 8u) != 0u) {
            let ways = end_facing(f.more.w);
            out.normal = select(ways[0], ways[1], c.y > 0.5);
        }
        // A run's rounded end faces out from its round at each corner, so it shades smooth.
        if ((f.kind.y & 4u) != 0u) {
            top = f.times.x;
            let ways = end_facing(select(f.more.w, f.times.y, c.y > 0.5));
            out.normal = normalize(mix(ways[0], ways[1], c.x) + vec3<f32>(1e-4, 0.0, 0.0));
        }
        out.at = vec2<f32>(mix(f.a.w, f.b.w, c.x), mix(top, mix(f.c.w, f.d.w, c.x), c.y));
        out.share = mix(f.times.z, f.times.w, c.y);
    } else if (f.kind.x == 0u) {
        // Foam: over the pool out from where the water lands, a little over the water.
        let s = c.x;
        let out_from = mix(-FALL_FOAM_BACK, 1.0, c.y) * f.more.y;
        let dir = normalize(mix(f.c.xy, f.d.xy, s));
        world = mix(f.a.xyz, f.b.xyz, s) + vec3<f32>(dir * out_from, FALL_FOAM_LIFT);
        out.normal = vec3<f32>(0.0, 0.0, 1.0);
        out.at = vec2<f32>(mix(f.a.w, f.b.w, s), out_from);
    } else if (f.kind.x == 3u) {
        // Bank: a strip along where the water lands, turned to face the eye, its
        // foot on the pool out in front of where the water meets it, so from in front its thick
        // part hides that line and its own foot fades into the water just behind it.
        let foot = mix(f.a.xyz, f.b.xyz, c.x);
        let height = mix(f.c.z, f.d.z, c.x);
        let to_eye = normalize(frame.camera.xyz - foot);
        // Upright as the eye sees it, set by its place alone, so a run's strips meet at a bend.
        var up = vec3<f32>(0.0, 0.0, 1.0) - to_eye * to_eye.z;
        if (dot(up, up) < 1e-4) {
            up = vec3<f32>(f.c.xy + f.d.xy, 0.0) + vec3<f32>(1e-4, 0.0, 0.0);
        }
        up = normalize(up);
        let q = c.y * 2.0 - 1.0;
        world = foot + up * (q + 1.0) * height;
        out.normal = to_eye;
        out.at = vec2<f32>(mix(f.a.w, f.b.w, c.x), q);
    } else {
        // Mist: a card turned to the eye, rising and swelling over its life, out from the fall.
        // The haze over the mist (kind 4) is the same, wider and slower.
        let lives = select(FALL_MIST_LIFE, FALL_HAZE_LIFE, f.kind.x == 4u);
        let life = fract(fall_clock(f) / lives + f.more.z * 0.618);
        let r = f.a.w * mix(0.6, 1.25, life);
        let centre = f.a.xyz + vec3<f32>(f.c.xy * f.a.w * (0.2 + 0.5 * life), f.a.w * (0.3 + FALL_MIST_RISE * life));
        let to_eye = normalize(frame.camera.xyz - centre);
        let right = normalize(cross(vec3<f32>(0.0, 0.0, 1.0), to_eye) + vec3<f32>(1e-4, 0.0, 0.0));
        let up = cross(to_eye, right);
        let q = c * 2.0 - 1.0;
        world = centre + (right * q.x + up * q.y) * r;
        out.normal = to_eye;
        out.at = q;
        out.share = sin(3.14159 * life);
    }
    out.world = world;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    return out;
}

// How much of a piece shows at its pixel beside what stands behind it, faded over `reach`.
fn fall_soft(in: FallOut, reach: f32) -> f32 {
    let d = textureLoad(g_depth, vec2<i32>(in.clip.xy), 0);
    if (d <= 0.0) {
        return 1.0;
    }
    let ndc = vec2<f32>(in.clip.x / frame.params.z * 2.0 - 1.0, 1.0 - in.clip.y / frame.params.w * 2.0);
    let h = frame.inv_view_proj * vec4<f32>(ndc, d, 1.0);
    let behind = view_depth_at(h.xyz / h.w) - view_depth_at(in.world);
    return clamp(behind / reach, 0.0, 1.0);
}

fn sheet_seen(in: FallOut, f: Fall, dir: vec3<f32>, bits: u32, indoor: bool) -> vec4<f32> {
    let clock = fall_clock(f);
    let seed = f.more.z;
    // The water's pattern moves down with it: a second into the fall now was a second less a
    // second ago.
    let p = vec2<f32>(in.at.x * FALL_ROPES.x + seed, (in.at.y - clock) * FALL_ROPES.y);
    let ropes = fall_noise(p);
    let streaks = fall_noise(vec2<f32>(p.x * 3.7 + 5.0, p.y * 2.3));
    let fine = fall_noise(vec2<f32>(p.x * 9.0 + 9.0, p.y * 5.0));
    let water = ropes * 0.55 + streaks * 0.3 + fine * 0.15;
    // Whiter as it falls, torn where the ropes run thin.
    // Water that has already fallen once in a cascade is churned from its start.
    let fallen = select(in.share, 0.5 + 0.5 * max(in.share, 0.0), (f.kind.y & 16u) != 0u);
    let white = smoothstep(FALL_WHITENS.x, FALL_WHITENS.y, fallen + (water - 0.5) * 1.3);
    // Between its ropes the water runs thin.
    let thick = smoothstep(0.2, 0.75, water);
    // How much of its own colour hides what is seen through it.
    var cover = mix(FALL_CLEAR, FALL_SOLID, white) * mix(mix(0.55, 0.92, white), 1.12, thick);
    // Seen slanting, from its side, the eye looks through more of it: as much more as the slant.
    let facing = max(abs(dot(normalize(in.normal), dir)), FALL_SIDE_FACING);
    cover = 1.0 - pow(1.0 - clamp(cover, 0.0, 0.999), 1.0 / facing);
    // Broken up where it lands.
    var a = 1.0 - smoothstep(0.9, 1.0, in.share + (ropes - 0.5) * 0.1);
    // Water that starts under the pool above needs no fade in at its top.
    var soft = fall_soft(in, mix(FALL_SOFT, FALL_FOOT_SOFT, smoothstep(0.7, 1.0, in.share)));
    if ((f.kind.y & 2u) == 0u) {
        a *= smoothstep(0.0, 0.03, in.share);
    } else {
        // Nor does it thin where it leaves the pool's edge, close over the rock.
        soft = mix(1.0, soft, smoothstep(0.02, 0.12, in.share));
    }
    if ((f.kind.y & 32u) != 0u) {
        // A fall modelled on this land rides it closely: only its foot fades into what it meets.
        soft = mix(1.0, soft, smoothstep(0.7, 1.0, in.share));
    }
    a = clamp(a, 0.0, 1.0) * soft;
    if (a <= 0.003) {
        discard;
    }
    var n = normalize(in.normal);
    if (dot(n, dir) > 0.0) {
        n = -n;
    }
    // The ropes bend its surface across.
    let tilt = (streaks - 0.5) * 0.5 * (1.0 - white);
    let across = normalize(cross(n, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-4, 0.0, 0.0));
    n = normalize(n + across * tilt);
    // Its white water, lit as a surface; how much of it there is to hide the clear water.
    let froth = cover * smoothstep(0.0, FALL_FROTHS, white * mix(0.7, 1.0, fine));
    var lit = forward_light(FALL_WHITE * mix(0.6, 1.0, streaks), in.world, n, -dir, 0.7, 0.0, 0.0, bits, in.clip.xy);
    // Clear water mirrors the sky.
    let fresnel = 0.02 + 0.98 * pow(1.0 - clamp(dot(n, -dir), 0.0, 1.0), 5.0);
    var mirror = vec3<f32>(0.0);
    if (!indoor) {
        mirror = fall_sky(reflect(dir, n)) * 0.8;
    }
    // Its clear water, shaded as its pool's is: what is behind it, bent by its rippled face
    // through its depth (the frame as drawn before it, `ice_behind`) and drunk by the pool's
    // water, and the pool's own colour by the light that reaches it.
    let deep = min(FALL_THICK / facing, FALL_DEEPEST) * FALL_BODY;
    let px = in.clip.xy;
    var uv = px / frame.params.zw;
    let out_at = frame.view_proj * vec4<f32>(in.world + refract(dir, n, 1.0 / 1.33) * deep, 1.0);
    if (out_at.w > 1e-3) {
        let q = out_at.xy / out_at.w;
        uv += clamp(vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5) - uv, vec2<f32>(-FALL_BEND), vec2<f32>(FALL_BEND));
    }
    let kept = exp(-fall_drink(f) * deep);
    var sun = frame.sun_light.rgb;
    var sky = frame.sky_light.rgb;
    if (!has(F_PHYSICAL)) {
        sun = pow(frame.sun.rgb, vec3<f32>(2.2));
        sky = pow(min(frame.ambient.rgb, vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    var sun_vis = 0.0;
    if (indoor) {
        sky = frame.indoor_light.rgb;
    } else {
        sun_vis = 1.0;
        if (has(F_SHADOWS)) {
            // `forward_light` has looked it up but where the face is turned from the sun.
            sun_vis = forward_sun;
            if (sun_vis < 0.0) {
                sun_vis = sun_shadow(in.world, n, view_depth_at(in.world), px);
            }
        }
    }
    let light_in = sun * max(frame.sun_dir.z, 0.0) * sun_vis + sky;
    let own = fall_tint(f) * light_in * pre_exposure();
    let clear = textureSampleLevel(ice_behind, samp_clamp, uv, 0.0).rgb * kept + own * (1.0 - kept)
        + mirror * fresnel;
    let white_water = through_air(lit + mirror * 0.08, in.world, dir, indoor);
    return vec4<f32>(mix(clear, white_water, froth), a);
}

// The sky falling water mirrors along `r`, without the sun's disc where the sky's own is drawn.
fn fall_sky(r: vec3<f32>) -> vec3<f32> {
    if (has(F_ATMOSPHERE)) {
        return sky_radiance(normalize(vec3<f32>(r.xy, max(r.z, 0.1))));
    }
    return sky_colour(r);
}

// A sheet's pool's own colour and what a metre of its water takes of each colour
// (`falls::pack_water`).
fn fall_tint(f: Fall) -> vec3<f32> {
    let p = u32(round(f.more.y));
    let q = vec3<f32>(vec3<u32>(p >> 16u, p >> 8u, p) & vec3<u32>(255u)) / 255.0;
    return q * q;
}

fn fall_drink(f: Fall) -> vec3<f32> {
    let p = f.kind.y >> 8u;
    let q = vec3<f32>(vec3<u32>(p >> 16u, p >> 8u, p) & vec3<u32>(255u)) / 255.0;
    return q * q * 4.0;
}

fn foam_seen(in: FallOut, f: Fall, dir: vec3<f32>, bits: u32, indoor: bool) -> vec4<f32> {
    let clock = fall_clock(f);
    let reach = f.more.y;
    let out_from = abs(in.at.y);
    // Spreading rings of churned water, thinning outward.
    let p = vec2<f32>(in.at.x * 0.5 + f.more.z, (out_from - clock * FALL_FOAM_SPREAD) * 0.7);
    let churn = fall_fbm(p);
    let bubbles = fall_noise(vec2<f32>(in.at.x * 2.3, (out_from - clock * FALL_FOAM_SPREAD) * 2.3) + 31.0);
    let heart = 1.0 - smoothstep(0.0, 1.0, out_from / reach);
    let edge = min(in.at.x, f.more.x - in.at.x);
    var a = smoothstep(0.5, 0.8, churn * 0.7 + bubbles * 0.3 + heart * 0.3) * heart * FALL_FOAM_STRENGTH;
    a *= smoothstep(-1.0, FALL_FRAY, edge + (churn - 0.5) * FALL_FRAY);
    // Seen edge on from the water's level it would be a bright line; the bank stands there.
    a *= smoothstep(0.03, 0.2, abs(dir.z));
    // Gone just behind where the water lands, under its sheet.
    a *= smoothstep(-FALL_FOAM_BACK * reach, 0.0, in.at.y + (churn - 0.5) * 0.5);
    // Fading into the rock and the bank it runs into, never cut off by them.
    a *= fall_soft(in, FALL_FOAM_SOFT);
    if (a <= 0.003) {
        discard;
    }
    var lit = forward_light(FALL_WHITE * mix(0.7, 1.0, bubbles), in.world, vec3<f32>(0.0, 0.0, 1.0), -dir,
                            0.8, 0.0, 0.0, bits, in.clip.xy);
    if (!indoor) {
        lit += fall_sky(reflect(dir, vec3<f32>(0.0, 0.0, 1.0))) * 0.08;
    }
    return vec4<f32>(through_air(lit, in.world, dir, indoor), a);
}

// Mist's light at a point, lit through as a cloud is: the sun past what shades it, whichever way
// the eye looks, the lamps, the bounce and the sky, never a mirror.
fn mist_light(world: vec3<f32>, v: vec3<f32>, bits: u32, px: vec2<f32>) -> vec3<f32> {
    let b = bits | G_FOLIAGE | G_NO_MIRROR;
    let depth = view_depth_at(world);
    var sun_vis = 1.0;
    if (has(F_SHADOWS) && (b & G_INDOOR) == 0u) {
        sun_vis = sun_shadow(world, frame.sun_dir.xyz, depth, px);
    }
    var lamp = LampLight(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    if (has(F_LAMPS)) {
        lamp = lamp_light(world, v, v, 1.0, vec3<f32>(0.04), b, depth, px, false);
    }
    var bounce = vec4<f32>(0.0);
    if (has(F_GI)) {
        bounce = probe_light(world, v, (b & G_INDOOR) != 0u);
    }
    return shade_lit(FALL_MIST_ALBEDO, v, v, 1.0, 0.0, 0.0, b, sun_vis, 1.0, lamp.diffuse, bounce);
}

// The bank: billows rolling slowly out of the water at the fall's foot, thickest low down and
// thinning upward into nothing, frayed at the run's ends.
fn bank_seen(in: FallOut, f: Fall, dir: vec3<f32>, bits: u32, indoor: bool) -> vec4<f32> {
    let clock = fall_clock(f);
    let seed = f.more.z;
    let q = in.at.y;
    let p = vec2<f32>(in.at.x * 0.2 + seed, q * 0.9 - clock * 0.12);
    let billow = fall_fbm(p + vec2<f32>(clock * 0.04, 0.0));
    let fine = fall_fbm(p * 2.7 + vec2<f32>(5.0 - clock * 0.09, 3.0));
    let top = 1.0 - smoothstep(-0.6, 0.9, q + (billow - 0.5) * 0.9);
    var a = smoothstep(-1.0, -0.7, q + (billow - 0.5) * 0.5) * top
        * smoothstep(0.2, 0.7, billow * 0.65 + fine * 0.35 + 0.1) * FALL_BANK_OPACITY;
    let edge = min(in.at.x, f.more.x - in.at.x) + (billow - 0.5) * FALL_FRAY;
    a *= smoothstep(0.0, FALL_FRAY, edge);
    let near = distance(frame.camera.xyz, in.world);
    a *= smoothstep(0.6, 1.6, near / max(f.c.z, 1.0));
    a *= fall_soft(in, FALL_BANK_SOFT);
    if (a <= 0.003) {
        discard;
    }
    let light = mist_light(in.world, -dir, bits, in.clip.xy)
        + mist_bow(f, in.world, in.clip.xy, dir, indoor, FALL_BANK_OPACITY);
    return vec4<f32>(through_air(light, in.world, dir, indoor), a);
}

fn mist_puff_seen(in: FallOut, f: Fall, dir: vec3<f32>, bits: u32, indoor: bool) -> vec4<f32> {
    let r2 = dot(in.at, in.at);
    if (r2 >= 1.0) {
        discard;
    }
    let clock = fall_clock(f);
    let seed = f.more.z;
    let billow = fall_fbm(in.at * 1.6 + vec2<f32>(seed * 3.1, seed * 1.7 - clock * 0.12));
    let haze = f.kind.x == 4u;
    // A puff is thick at its heart; the haze is a thin veil out to its edge.
    let body = select((1.0 - r2) * (1.0 - r2), 1.0 - r2, haze);
    var a = smoothstep(select(0.15, 0.0, haze), 0.75, billow * 0.7 + body * 0.6) * body * in.share
        * select(FALL_MIST_OPACITY, FALL_HAZE_OPACITY, haze);
    // Thin near the eye, so standing in it is a haze, not a wall.
    let near = distance(frame.camera.xyz, in.world);
    a *= smoothstep(0.6, 1.6, near / max(f.a.w, 1.0));
    a *= fall_soft(in, 1.5);
    if (a <= 0.003) {
        discard;
    }
    let light = mist_light(in.world, -dir, bits, in.clip.xy)
        + mist_bow(f, in.world, in.clip.xy, dir, indoor, select(FALL_MIST_OPACITY, FALL_HAZE_OPACITY, haze));
    return vec4<f32>(through_air(light, in.world, dir, indoor), a);
}

// Sunlight bent through the drops: the bow, where mist lies at its angle. The haze sets how far
// it shows and how strong; the thicker mist under and before it (hiding `opacity` at its heart)
// carries it as faintly as the haze would, so where the layers lie over one another the bow runs
// on unbroken and even.
fn mist_bow(f: Fall, world: vec3<f32>, px: vec2<f32>, dir: vec3<f32>, indoor: bool, opacity: f32) -> vec3<f32> {
    if (indoor) {
        return vec3<f32>(0.0);
    }
    let bow = fall_bow(dir, frame.sun_dir.xyz, bitcast<f32>(f.kind.w));
    if (dot(bow, bow) <= 0.0) {
        return vec3<f32>(0.0);
    }
    // Only drops the sun reaches bend its light: mist in a cliff's shade shows no bow.
    var sun_vis = 1.0;
    if (has(F_SHADOWS)) {
        sun_vis = sun_shadow(world, frame.sun_dir.xyz, view_depth_at(world), px);
    }
    return bow * frame.sun_light.rgb * sun_vis * FALL_BOW_GAIN * FALL_HAZE_OPACITY / opacity;
}

fn fall_seen(in: FallOut) -> vec4<f32> {
    let f = falls[in.index];
    let dir = normalize(in.world - frame.camera.xyz);
    let indoor = (f.kind.y & 1u) != 0u;
    let bits = select(0u, G_INDOOR, indoor);
    if (f.kind.x == 1u) {
        return sheet_seen(in, f, dir, bits, indoor);
    }
    if (f.kind.x == 0u) {
        return foam_seen(in, f, dir, bits, indoor);
    }
    if (f.kind.x == 3u) {
        return bank_seen(in, f, dir, bits, indoor);
    }
    return mist_puff_seen(in, f, dir, bits, indoor);
}

@fragment
fn fs_fall(in: FallOut) -> SortedOut {
    var out = sorted_out(fall_seen(in), false);
    // The moving water keeps no history in the upscaler.
    out.reactive = vec4<f32>(clamp(out.colour.a, 0.0, 1.0));
    return out;
}

@fragment
fn fs_fall_oit(in: FallOut) -> OitOut {
    return oit_out(fall_seen(in), false, in.world);
}
