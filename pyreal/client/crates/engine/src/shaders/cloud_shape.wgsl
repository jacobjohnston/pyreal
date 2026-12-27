// The volumetric clouds' shape (render-hifi's): how much light a metre of them takes anywhere in
// their layer, shared by their march and their shadows on the land. The including file declares
// the fine detail `detail` and the sampler that wraps it, `wrap_sampler`.

// How many times thicker than the deck's own see-through a column of cloud is, straight up,
// where its cover is thin and where it is thickest.
const THIN: f32 = 1.0;
const THICK: f32 = 2.0;
// How much denser than that a cloud's own body is, so its edges read as edges.
const DENSITY: f32 = 3.0;
// The longest stretch of the layer a line is stepped through, metres.
const MOST_SPAN: f32 = 30000.0;
// The fine detail's texels across one period.
const DETAIL_TEXELS: f32 = 64.0;
// How many periods of the fine detail one period of a deck's picture holds (clouds.rs's
// `DETAIL_PER_PICTURE`).
const DETAIL_PER_PICTURE: f32 = 8.0;
// The planet's radius in metres: the sky model's, for the clouds' curve to the horizon.
const PLANET_METRES: f32 = 6360000.0;

// How far along a ray climbing at `mu` (the sine of its elevation) it meets the sphere `h`
// metres over the eye: the rationalised form, so the planet's size takes no precision.
fn shell(mu: f32, h: f32) -> f32 {
    let r = PLANET_METRES;
    let k = h * (2.0 * r + h);
    return k / max(r * mu + sqrt(max(r * r * mu * mu + k, 0.0)), 1e-3);
}

// How high over the eye a ray climbing at `mu` is, `t` metres along it, over the planet's curve.
fn height_along(mu: f32, t: f32) -> f32 {
    return t * mu + t * t * (1.0 - mu * mu) / (2.0 * PLANET_METRES);
}

// How much of the layer's depth a column of cloud reaches, from its cover.
fn column_top(c: f32) -> f32 {
    return mix(0.3, 1.0, sqrt(c));
}

// The fine detail at `q` (in its periods), read at level `fine` and faded toward its mean where
// it is finer than the footprint calls for.
fn billow(q: vec3<f32>, fine: f32) -> f32 {
    let n = textureSampleLevel(detail, wrap_sampler, q, fine).r;
    return mix(0.5, n, 1.0 - smoothstep(3.0, 5.0, fine));
}

// How many times over the closed sheet hides what lies behind it, straight up; how much of the
// layer its swells lift its base by, in plain rain and in a storm, and over how much more it
// thickens to the whole.
const SHEET_TAU: f32 = 14.0;
const SHEET_SWELL: vec2<f32> = vec2<f32>(0.2, 0.36);
const SHEET_SOFT: f32 = 0.14;
// How far behind its thickest patches its thinnest are while it gathers.
const SHEET_PATCHES: f32 = 0.7;
// How far its patches' edges are torn.
const SHEET_TORN: f32 = 0.6;
// How much of the layer its first veil is deep.
const SHEET_THIN: f32 = 0.3;

// How far the sky has closed into one sheet (`clouds::shut`).
fn shut() -> f32 {
    return bitcast<f32>(air.deck_info.y);
}

// How overcast the broken clouds are.
fn overcast() -> f32 {
    return bitcast<f32>(air.deck_info.w);
}

// How far up the closed sheet, and the broken clouds, `z` metres over the eye is, 0 to 1 within them.
fn up_sheet(z: f32) -> f32 {
    return (z - air.cloud_slabs.z) / max(air.cloud_slabs.w, 1.0);
}

fn up_broken(z: f32) -> f32 {
    return (z - air.cloud_slabs.x) / max(air.cloud_slabs.y, 1.0);
}

// An ambience's own sheet, wound about its eye (`clouds::VORTEX_TURN`): how far out its winding
// falls off, metres; how tightly its bands spiral; how much further round those near the eye go each
// cycle, radians; its arms, and how much of its swells they are; and the eye's own size, metres.
const VORTEX_REACH: f32 = 900.0;
const VORTEX_WIND: f32 = 2.2;
const VORTEX_SPIN: f32 = 5.0;
const VORTEX_ARMS: f32 = 3.0;
const VORTEX_ARM: f32 = 0.09;
const VORTEX_EYE: f32 = 300.0;

// How far up its base an ambience's own sheet is lifted over render-space `p`, 0 to 1: the sheet's
// broad soft swells drawn out into bands that spiral in to its eye, faster the nearer it.
fn vortex(p: vec2<f32>, footprint: f32) -> f32 {
    let v = p - air.cloud_vortex.xy;
    let r = length(v);
    let near = 1.0 / (1.0 + (r * r) / (VORTEX_REACH * VORTEX_REACH));
    let wound = air.cloud_vortex.z + VORTEX_WIND * log(0.5 + r / VORTEX_EYE);
    let fine = log2(max(footprint * DETAIL_TEXELS * air.cloud_march.z, 1.0));
    // Two windings, each laid afresh while the other shows, so neither winds up for good.
    var n = 0.0;
    var whole = 0.0;
    for (var k = 0.0; k < 2.0; k += 1.0) {
        let age = fract(air.cloud_vortex.w + 0.5 * k);
        let shown = 1.0 - abs(2.0 * age - 1.0);
        let turn = wound + VORTEX_SPIN * near * (age - 0.5);
        let c = cos(turn);
        let s = sin(turn);
        let q = vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y) * air.cloud_march.z + 0.37 * k;
        let b = 0.4 * billow(vec3<f32>(q * 0.5, air.cloud_offset.z), max(fine - 1.0, 0.0))
            + 0.35 * billow(vec3<f32>(q * 1.4 + 0.61, air.cloud_offset.z), fine + 0.5)
            + 0.25 * billow(vec3<f32>(q * 3.7 + 0.17, air.cloud_offset.z), fine + 1.9);
        n += shown * (b - 0.5);
        whole += shown * shown;
    }
    n /= sqrt(whole);
    let arm = cos(VORTEX_ARMS * (atan2(v.y, v.x) + wound));
    n += VORTEX_ARM * arm * smoothstep(0.0, VORTEX_EYE, r) * exp(-r / (6.0 * VORTEX_REACH));
    // The eye lies open and high, the wall round it low and dark.
    let out = r / VORTEX_EYE + 1.5 * n;
    n += 0.35 * (1.0 - smoothstep(0.5, 1.0, out)) - 0.2 * exp(-squared((out - 1.4) * 2.2));
    return smoothstep(-0.2, 0.2, n);
}

// How far the last of the sheet met was lifted, which its colour under an ambience goes by.
var<private> sheet_lift: f32 = 0.0;

// How much light a metre of the closed sheet takes over render-space `p`, `z` metres over the eye:
// unbroken, its base swelling broadly and softly. While the sky closes it gathers where it stands,
// a veil thickening in broad patches that run together.
fn sheet(p: vec2<f32>, z: f32, footprint: f32, octaves: u32) -> f32 {
    let h = up_sheet(z);
    let closed = shut();
    if (closed <= 0.0 || h <= 0.0 || h > 1.0) {
        return 0.0;
    }
    let q = (p + air.cloud_sheet.xy) * air.cloud_march.zw;
    let fine = log2(max(footprint * DETAIL_TEXELS * air.cloud_march.z, 1.0));
    // Laid by whole parts of the picture's period, and turning over whole, so neither jumps.
    var swell = billow(vec3<f32>(q * vec2<f32>(0.125, 0.25), air.cloud_offset.z), max(fine - 2.0, 0.0));
    if (octaves > 0u) {
        let less = billow(vec3<f32>(q * vec2<f32>(0.5, 0.375) + 0.37, air.cloud_offset.z + 0.5), max(fine - 1.0, 0.0));
        swell = mix(swell, less, 0.4);
    }
    var lift = smoothstep(0.25, 0.75, swell);
    if (air.cloud_sheet.z > 0.0) {
        lift = mix(lift, vortex(p, footprint), air.cloud_sheet.z);
    }
    sheet_lift = lift;
    // Its first patches show early, for they start thin and torn.
    var gathered = pow(closed, 0.65) * (1.0 + SHEET_PATCHES) - SHEET_PATCHES * lift;
    if (gathered <= 0.0) {
        return 0.0;
    }
    // Its patches' edges are torn like any cloud's, less as they run together.
    if (octaves > 0u && closed < 1.0) {
        let at = vec3<f32>(q, h * air.cloud_slabs.w * air.cloud_march.z + air.cloud_offset.z);
        let torn = 0.5 * billow(at, fine) + 0.35 * billow(at * 4.0 + 0.37, fine + 2.0)
            + 0.15 * billow(at * 16.0 + 0.71, fine + 4.0);
        gathered -= SHEET_TORN * (1.0 - closed) * smoothstep(0.35, 0.65, torn);
        if (gathered <= 0.0) {
            return 0.0;
        }
    }
    gathered = min(gathered, 1.0);
    let base = mix(SHEET_SWELL.x, SHEET_SWELL.y, air.cloud_storm.x) * lift;
    // A thin patch lies flat, low in the layer, and grows up through it: whole, it would hang as a
    // curtain.
    let top = mix(base + SHEET_THIN, 1.0 + SHEET_SOFT, gathered * gathered);
    let slab = 1.0 - smoothstep(top - SHEET_SOFT, top, h);
    return smoothstep(base, base + SHEET_SOFT, h) * slab * SHEET_TAU * gathered * gathered * gathered
        / max(air.cloud_slabs.w, 1.0) * clamp(air.cloud.y, 0.0, 1.0);
}

// How much light a metre of the broken clouds takes there: the deck's, and while the sky turns to
// another day's the old deck's thinning out as it forms.
fn broken_cloud(p: vec2<f32>, z: f32, footprint: f32, octaves: u32) -> f32 {
    let h = up_broken(z);
    if (shut() >= 1.0 || h <= 0.0 || h > 1.0) {
        return 0.0;
    }
    // An ambience's own sheet takes their place before it has closed.
    let left = 1.0 - smoothstep(0.0, 0.6, air.cloud_sheet.z);
    if (left <= 0.0) {
        return 0.0;
    }
    let now = left * deck_cloud(air.deck_info.x, p + air.cloud_offset.xy, air.cloud_laying, air.cloud_old.w, h, footprint, octaves);
    if (air.cloud_old.z <= 0.0) {
        return now;
    }
    return now + left * deck_cloud(air.deck_info.z, p + air.cloud_old.xy, air.cloud_old_laying, air.cloud_old.z, h, footprint, octaves);
}

// How much light a metre of cloud takes over render-space `p`, `z` metres over the eye.
fn extinction(p: vec2<f32>, z: f32, footprint: f32, octaves: u32) -> f32 {
    return sheet(p, z, footprint, octaves) + broken_cloud(p, z, footprint, octaves);
}

// How much light a metre of one deck's broken cloud takes at `w` in its world, `h` of the way up the
// layer, read over a footprint `footprint` metres across: its picture `slot` laid by `l`, `shown` of
// it left, thinner and less wide; `octaves` of the finest detail eat its edges (none: the coarsest billows alone, for the
// sun's light through it).
fn deck_cloud(slot: u32, w: vec2<f32>, l: vec4<f32>, shown: f32, h: f32, footprint: f32, octaves: u32) -> f32 {
    if (shown <= 0.0) {
        return 0.0;
    }
    let size = f32(textureDimensions(textures[slot]).x);
    let lod = max(log2(footprint * abs(l.y) * size), 0.0);
    let retail = textureSampleLevel(textures[slot], samp_repeat, vec2<f32>(l.x + l.y * w.x, l.z + l.w * w.y), lod).a;
    // The share of the sky the deck's picture covers there: its thin veils open into gaps.
    let open = smoothstep(0.3, 1.0, retail);
    // Light rain or snow closes the sky partly over, an overcast more.
    let closed = mix(open, 0.85 + 0.15 * open, air.cloud_storm.z);
    let cover = clamp(mix(closed, 0.95 + 0.05 * open, overcast()) * air.cloud.y * mix(0.6, 1.0, shown), 0.0, 1.0);
    if (cover < 0.01) {
        return 0.0;
    }
    let per = abs(l.yw) * DETAIL_PER_PICTURE;
    let q = vec3<f32>(w * per, h * air.cloud_slabs.y * per.x + air.cloud_offset.z);
    let fine = log2(max(footprint * DETAIL_TEXELS * per.x, 1.0));
    let share = air.cloud_sky.w;
    let n1 = billow(q, fine);
    var n2 = 0.5;
    if (octaves > 0u) {
        n2 = billow(q * 4.0 + vec3<f32>(0.37, 0.61, 0.13), fine + 2.0);
    }
    // Billows where the noise stands over what the cover leaves clear; with no detail, the cover
    // alone.
    let n = 0.5 + (0.65 * n1 + 0.35 * n2 - 0.5) * share * 1.6;
    let c = clamp((n - (1.0 - cover)) / max(cover, 0.05), 0.0, 1.0);
    if (c < 0.01) {
        return 0.0;
    }
    let top = column_top(c);
    // A flat base and a rounded top.
    let shape = smoothstep(0.0, 0.08, h) * (1.0 - smoothstep(top * 0.45, top, h));
    if (shape < 0.01) {
        return 0.0;
    }
    // The smallest billows eat into the thin edges, finer with each octave; with none, the edges
    // only draw in.
    var n3 = 0.5;
    if (octaves >= 2u) {
        n3 = billow(q * 16.0 + vec3<f32>(0.71, 0.29, 0.53), fine + 4.0);
    }
    if (octaves >= 3u) {
        n3 = mix(n3, billow(q * 48.0 + vec3<f32>(0.19, 0.83, 0.47), fine + 5.6), 0.3);
    }
    let erosion = share * 0.42 * n3;
    let s = clamp((c * shape - erosion) / max(1.0 - erosion, 0.05), 0.0, 1.0);
    let tau = -log(1.0 - 0.97 * c) * mix(THIN, THICK, c * c);
    let column = air.cloud_slabs.y * top * 0.7;
    return s * tau * shown * shown * DENSITY / max(column, 1.0);
}

// The Henyey-Greenstein phase, against an even spread's.
fn hg(mu: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * mu, 1e-4), 1.5);
}

// How much of the sun comes through the layer to the point `q` (render space) of its base: along
// the sun's line up through its depth in six steps, the cover read over `footprint` metres.
fn sun_through(q: vec2<f32>, footprint: f32) -> f32 {
    let sun = frame.sun_dir.xyz;
    let depth = air.cloud.w;
    let rise = depth / max(sun.z, 0.05);
    var tau = 0.0;
    for (var k = 0.0; k < 6.0; k += 1.0) {
        let h = (k + 0.5) / 6.0;
        tau += extinction(q + sun.xy * (h * rise), air.cloud.z + h * depth, max(footprint, rise / 24.0), 0u) * rise / 6.0;
    }
    return exp(-tau);
}
