// The lamps' light on a lit point: its cluster's lamps, each an inverse-square light windowed to
// its reach (the client's: its colour over the distance, cut at its range), flickering with the
// game's clock, and shadowed where a ray-traced shadow slot says.

@group(3) @binding(2) var<storage, read> lamps: array<Lamp>;
@group(3) @binding(3) var<storage, read> cluster_counts: array<u32>;
@group(3) @binding(4) var<storage, read> cluster_lamps: ClusterLamps;
// The nearest shadowed lamps' visibility, one channel a slot.
@group(3) @binding(5) var lamp_shadow: texture_2d<f32>;

struct LampLight {
    // Irradiance (scene units), or the client's light to sum in its colour space.
    diffuse: vec3<f32>,
    specular: vec3<f32>,
    // How a lamp's own glass and flame glow round it: its colour, on screen over the surface's.
    glow: vec3<f32>,
}

// How brightly a lamp's glowing part shows, in multiples of its surface's colour on screen.
const LAMP_GLOW: f32 = 1.5;

// Where the lamps lighting target pixel `px` at view distance `depth` begin in the clusters' lists,
// and how many they are: `CLUSTER_NONE` past the last slice.
const CLUSTER_NONE: vec2<u32> = vec2<u32>(0xFFFFFFFFu, 0u);
fn cluster_of(px: vec2<f32>, depth: f32) -> vec2<u32> {
    let n = frame.cluster_z.x;
    let f = frame.cluster_z.y;
    if (depth >= f || frame.cluster.w == 0u) {
        return CLUSTER_NONE;
    }
    let s = u32(clamp(floor(log(max(depth, n) / n) / log(f / n) * f32(frame.cluster.z)), 0.0,
                      f32(frame.cluster.z - 1u)));
    let tile = vec2<u32>(px / f32(frame.lists.y));
    let t = min(tile, frame.cluster.xy - 1u);
    let c = t.x + t.y * frame.cluster.x + s * frame.cluster.x * frame.cluster.y;
    // Held to the frame's lamps, the most the build counts: a count read wrong would run a pixel's
    // loops for seconds, and lose the device.
    return vec2<u32>(cluster_counts[1u + c * 2u], min(cluster_counts[2u + c * 2u], frame.cluster.w));
}

// A lamp's light as the client lights a room, unshadowed and steady, in its own colour space:
// only the dats' own lights. A moving object's (and the viewer's) is Direct3D's, its colour over
// the distance facing it, to its range. Any other is burned into the room: wrapped half way round,
// over the distance cubed past a metre, to 1.3 of its falloff, no more than its colour.
//#if natural-edges
fn retail_lamp(l: Lamp, n: vec3<f32>, to: vec3<f32>, d: f32, facing: f32) -> vec3<f32> {
//#else
fn retail_lamp(l: Lamp, n: vec3<f32>, to: vec3<f32>, d: f32, through: f32) -> vec3<f32> {
//#end
    if ((l.flags & 1024u) == 0u || (l.flags & 2048u) != 0u) {
        return vec3<f32>(0.0);
    }
    if ((l.flags & 131072u) != 0u) {
        return lamp_retail(l) * max(dot(n, to / d), 0.0) / d;
    }
    let reach = l.range * (1.3 / 1.5);
//#if natural-edges
    let n_dot = (facing + d * 0.5) * 0.6666667;
//#else
    let n_dot = (mix(dot(n, to), max(dot(n, to), 0.0), through) + d * 0.5) * 0.6666667;
//#end
    if (d >= reach || n_dot <= 0.0) {
        return vec3<f32>(0.0);
    }
    let denom = select(d, d * d * d, d > 1.0);
    let retail = lamp_retail(l);
    return min(retail * (1.0 - d / reach) * (n_dot / denom), retail / max(l.intensity, 1e-6));
}

// How far `l`, `to` away, lights `p` through a wall: from another room (outside its own room's box,
// its first) and just behind the face. Such light takes no shape from the face's angle to the lamp,
// as the client's corners don't; a lamp further behind keeps it, as an open hall's next room does.
fn lamp_through(l: Lamp, p: vec3<f32>, n: vec3<f32>, to: vec3<f32>) -> f32 {
    if (l.rooms_count == 0u) {
        return 0.0;
    }
    let b = lamps[l.rooms_first];
    if (all(p >= b.position - ROOM_SLACK) && all(p <= b.colour + ROOM_SLACK)) {
        return 0.0;
    }
    return 1.0 - smoothstep(THROUGH_NEAR, THROUGH_FAR, -dot(n, to));
//#if natural-edges
}

// The faces of the rounded corner `lamp_light` lights and their shares of its light: the two beside
// the arc, and the way the edge runs. All 0 off one. The lighting sets them for each pixel; no other
// caller does.
var<private> lamp_arc: array<vec3<f32>, 3>;
var<private> lamp_arc_share: vec3<f32> = vec3<f32>(0.0);

// Sets `lamp_arc` for normal `n` on the arc between `faces`.
fn set_lamp_arc(faces: mat2x3<f32>, n: vec3<f32>) {
    let c = dot(faces[0], faces[1]);
    let axis = normalize(cross(faces[0], faces[1]));
    let along = dot(n, axis);
    // How far round from the first face to the second, 0 to 1; a normal bent past a face lies
    // between it and the other's mirror image.
    let at = clamp(angle_of(vec2<f32>(dot(n, faces[0]), dot(n, cross(axis, faces[0])))) / acos(clamp(c, -1.0, 1.0)), -1.0, 2.0);
    lamp_arc[0] = select(faces[0], 2.0 * c * faces[1] - faces[0], at > 1.0);
    lamp_arc[1] = select(faces[1], 2.0 * c * faces[0] - faces[1], at < 0.0);
    lamp_arc[2] = axis * sign(along);
    let round = 1.0 - along * along;
    let second = sin(at * 1.5707963);
    lamp_arc_share = vec3<f32>(round * (1.0 - second * second), round * second * second, along * along);
}

// How far `l`, `to` away (`d` metres), stands before a face as the client burns a room's lights. A
// rounded corner takes what its flat faces do, by their shares: the light through a wall is a flat
// face's alone.
fn lamp_facing(l: Lamp, p: vec3<f32>, n: vec3<f32>, to: vec3<f32>, d: f32) -> f32 {
    if (all(lamp_arc_share == vec3<f32>(0.0))) {
        return mix(dot(n, to), max(dot(n, to), 0.0), lamp_through(l, p, n, to));
    }
    var sum = 0.0;
    for (var k = 0u; k < 3u; k++) {
        let at = dot(lamp_arc[k], to);
        sum += lamp_arc_share[k] * max(mix(at, max(at, 0.0), lamp_through(l, p, lamp_arc[k], to)), d * -0.5);
    }
    return sum;
//#end
}

// How far behind a face a lamp in another room lights it through the wall, metres: fully to the
// first, not past the second.
const THROUGH_NEAR: f32 = 0.6;
const THROUGH_FAR: f32 = 1.2;

// Whether `l` lights `p`: inside one of its rooms' boxes, so no wall passes its light.
fn lamp_reaches(l: Lamp, p: vec3<f32>) -> bool {
    // Held to `lamps::ROOMS_PER_LAMP`, the most any lamp is given, as `cluster_of`'s count is.
    for (var j = 0u; j < min(l.rooms_count, 24u); j++) {
        let b = lamps[l.rooms_first + j];
        if (all(p >= b.position - ROOM_SLACK) && all(p <= b.colour + ROOM_SLACK)) {
            return true;
        }
    }
    return l.rooms_count == 0u;
}

// How far outside a room's box a lamp still lights, metres: the box's own wall faces.
const ROOM_SLACK: f32 = 0.15;

// `traced`: the point is the G-buffer's at `px`, so the ray-traced shadows there are its own
// (a translucent surface's are not).
// How much of a film of rain the surface `lamp_light` lights carries, 0 to 1, faded by day as the
// lamps' glow is: outdoors only a wet surface mirrors the lamps, and only where this is above a
// trace. The lighting sets it for each pixel; no other caller does.
var<private> lamp_wet: f32 = 0.0;
// The face of that film, which mirrors them.
var<private> lamp_film_n: vec3<f32> = vec3<f32>(0.0, 0.0, 1.0);
const LAMP_WET_LEAST: f32 = 0.01;

// The lamps object `own` carries itself, as its clear body shows them from inside: each one's
// colour, its brightest channel one, by how much of its light it has left.
fn lamp_within(own: u32, depth: f32, px: vec2<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let cluster = cluster_of(px, depth);
    for (var k = 0u; k < cluster.y; k++) {
        let l = lamps[cluster_lamps.lists[cluster.x + k]];
        if ((l.object & 0xFFFFFFu) != own) {
            continue;
        }
        let retail = lamp_retail(l);
        let top = max(retail.r, max(retail.g, retail.b));
        sum += retail / max(top, 1e-4) * saturate(top);
    }
    return sum;
}

// `lamp_light` outdoors under the physical light: the sum of the client's lamp light (its colour over
// the distance), and what a wet surface mirrors of it, from each lamp's words of this frame alone.
fn outdoor_lamps(cluster: vec2<u32>, world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, rough: f32,
                 f0: vec3<f32>, bits: u32, shadow: vec4<f32>) -> LampLight {
    var out: LampLight;
    out.glow = vec3<f32>(0.0);
    let foliage = (bits & G_FOLIAGE) != 0u;
    // A volume takes a lamp from every side, and neither magic light nor one within it (a
    // creature's own).
    let hollow = (bits & G_VOLUME) != 0u;
    let volume = (bits & (G_VOLUME | G_VOLUME_LIT)) != 0u;
    // A blade of grass takes it as the ground under it does, with no gain of its own, and no more
    // of it than the ground's darker face would.
    let face = select(n, vec3<f32>(0.0, 0.0, 1.0), foliage);
    let share = select(1.0, 0.45, foliage);
    var outdoors = vec3<f32>(0.0);
    var mirrored = vec3<f32>(0.0);
    for (var k = 0u; k < cluster.y; k++) {
        let at = cluster_lamps.lists[cluster.x + k];
        let place = cluster_lamps.now[at].place;
        var to = place.xyz - world;
        var d2 = max(dot(to, to), 1e-4);
        if (place.w < 0.0) {
            // A beam's, from its rod's nearest point.
            to = lamp_at(lamps[at], world) - world;
            d2 = max(dot(to, to), 1e-4);
        }
        // Past its reach, as a room's lamp always is here.
        let x2 = d2 * abs(place.w);
        if (x2 >= 1.0) {
            continue;
        }
        let light = cluster_lamps.now[at].light;
        let marks = u32(light.w);
        let d = sqrt(d2);
        let dir = to / d;
        var took = clamp((dot(face, dir) + 0.1) / 1.1, 0.0, 1.0);
        if (hollow) {
            if ((marks & 256u) != 0u) {
                continue;
            }
            took = smoothstep(0.5, 2.0, d);
        } else if (volume) {
            took = 1.0;
        }
        var vis = 1.0;
        let slot = marks & 255u;
        if (slot < 4u) {
            vis = shadow[slot];
        }
        let e = light.rgb * (outdoor_far(d2, x2) * vis);
        outdoors += e * took;
        if (lamp_wet > LAMP_WET_LEAST) {
            let fdl = dot(lamp_film_n, dir);
            if (fdl > 0.0) {
                mirrored += ggx(lamp_film_n, v, dir, lamp_rough(rough, d), f0) * fdl * e;
            }
        }
        // Its glass and flame.
        if (d < 0.5) {
            let glow = cluster_lamps.now[at].glow;
            if (d < glow.w) {
                let g = 1.0 - d / glow.w;
                out.glow = max(out.glow, glow.rgb * g * g * (3.0 - 2.0 * g));
            }
        }
    }
    let scale = outdoor_lamp_scale();
    out.diffuse = outdoors * share * scale;
    out.specular = mirrored * lamp_wet * scale;
    return out;
}

fn lamp_light(world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, rough: f32, f0: vec3<f32>,
              bits: u32, depth: f32, px: vec2<f32>, traced: bool) -> LampLight {
    var out: LampLight;
    out.diffuse = vec3<f32>(0.0);
    out.specular = vec3<f32>(0.0);
    out.glow = vec3<f32>(0.0);
    let cluster = cluster_of(px, depth);
    if (cluster.x == CLUSTER_NONE.x) {
        return out;
    }
    let indoor = (bits & G_INDOOR) != 0u;
    let foliage = (bits & G_FOLIAGE) != 0u;
    var shadow = vec4<f32>(1.0);
    if (traced && has(F_LAMP_RAYS)) {
        shadow = half_size(lamp_shadow, px);
    }
    if (has(F_PHYSICAL) && !indoor) {
        return outdoor_lamps(cluster, world, n, v, rough, f0, bits, shadow);
    }
    // Retail's sum of a room's lamps (each its colour over the distance), as the physical light's
    // floor indoors.
    var summed = vec3<f32>(0.0);
    // Magic lights' share of it, whitened by retail's clamp rather than held to their hue.
    var magic_summed = vec3<f32>(0.0);
    for (var k = 0u; k < cluster.y; k++) {
        let at = cluster_lamps.lists[cluster.x + k];
        let l = lamps[at];
        // A lamp in a room lights the rooms; one outdoors, the outdoors.
        if (((l.flags & 256u) != 0u) != indoor) {
            continue;
        }
        let to = lamp_at(l, world) + cluster_lamps.now[at].place.xyz - world;
        let d2 = max(dot(to, to), 1e-4);
        let d = sqrt(d2);
        if (d >= l.range || !lamp_reaches(l, world)) {
            continue;
        }
        let dir = to / d;
        let ndl = dot(n, dir);
        var lit = max(ndl, 0.0);
        if (foliage) {
            lit = mix(lit, abs(ndl), 0.7);
        }
        // A volume takes a lamp from every side, and neither magic light nor one within it (a
        // creature's own).
        let volume = (bits & (G_VOLUME | G_VOLUME_LIT)) != 0u;
        if ((bits & G_VOLUME) != 0u) {
            if (magic(l)) {
                continue;
            }
            lit = smoothstep(0.5, 2.0, d);
        } else if (volume) {
            lit = 1.0;
        }
        let flame = cluster_lamps.now[at].light.xyz;
        // Lamps alike in one place (a fixture placed twice) are one record, counted for each.
        let copies = lamp_copies(l);
        var vis = 1.0;
        let slot = l.slot & 255u;
        if (slot < 4u) {
            vis *= shadow[slot];
        }
        if (has(F_PHYSICAL)) {
            // Its colour in retail's colour space, its brightest channel one.
            let retail = lamp_retail(l);
            let top = max(max(retail.r, max(retail.g, retail.b)), 1e-4);
            let tint = pow(retail.rgb / top, vec3<f32>(1.0 / 2.2));
            // The rooms may deepen a flame's flicker (`frame.rooms.w`), as a candle's shadows dance.
            let deeper = frame.rooms.w;
            let room_flame = select(flame, max(mix(vec3<f32>(1.0), flame, deeper), vec3<f32>(0.0)), deeper != 1.0);
            let e = room_lamp(l, d2) * room_flame * vis * copies;
            {
                // The client's burn of a cell's lights: wrapped half way round, over the square
                // of the distance past a metre, to 1.3 of its falloff, each no more than its colour.
//#if natural-edges
                let wrapped = select(max(lamp_facing(l, world, n, to, d) / d + 0.5, 0.0) * 0.6666667, lit, volume);
//#else
                let wrapped = select(max(mix(ndl, max(ndl, 0.0), lamp_through(l, world, n, to)) + 0.5, 0.0) * 0.6666667, lit, volume);
//#end
                let reach = max(1.0 - d / (l.range * (1.3 / 1.5)), 0.0);
                let strength = select(top, min(top, MAGIC_INTENSITY), magic(l));
                let one = min(tint * strength * reach * wrapped / max(d2, 1.0), tint) * room_flame * copies;
                if (magic(l)) {
                    magic_summed += one;
                } else {
                    summed += one;
                }
            }
            out.diffuse += e * lit;
            if (ndl > 0.0) {
                out.specular += ggx(n, v, dir, lamp_rough(rough, d), f0) * ndl * e;
            }
        } else if (volume) {
            // A volume takes the client's light as its colour over the distance, to its range.
            out.diffuse += lamp_retail(l) * flame * (lit / max(d, 1.0)) * (1.0 - smoothstep(0.85, 1.0, d / l.range)) * vis * copies;
        } else {
//#if natural-edges
            out.diffuse += retail_lamp(l, n, to, d, lamp_facing(l, world, n, to, d)) * copies;
//#else
            out.diffuse += retail_lamp(l, n, to, d, lamp_through(l, world, n, to)) * copies;
//#end
        }
    }
    if (indoor && has(F_PHYSICAL)) {
        out.diffuse = max(out.diffuse, room_floor(summed, magic_summed));
    }
    return out;
}

// Retail sums a room's ambient and its lamps (`summed`, magic's apart) in its own colour space and
// clamps: the light between the pools is far more than an inverse square leaves. That sum, made
// linear at the room's scale, is the least a room's point takes, with or without a lamp in view;
// this is what it adds to the room's own light. The rooms may keep only a share of the lamps' part
// (`frame.rooms.y`), so their pools show over it. Held under one by its brightest channel, so a
// lamp's pool keeps its warmth rather than whitening.
fn room_floor(summed: vec3<f32>, magic_summed: vec3<f32>) -> vec3<f32> {
    let scale = room_whole();
    // A sealed room's ambient (`frame.rooms.x`): as retail's dungeons read, not the client's bare 0.2.
    let ambient = select(frame.indoor.rgb, max(frame.indoor.rgb, vec3<f32>(frame.rooms.x)), frame.indoor.w > 0.5);
    let share = frame.rooms.y;
    let sum = ambient + summed * share;
    let held = min(sum / max(max(sum.r, max(sum.g, sum.b)), 1.0) + magic_summed * share, vec3<f32>(1.0));
    let implied = pow(held, vec3<f32>(2.2)) * scale;
    return implied - frame.indoor_light.rgb;
}
