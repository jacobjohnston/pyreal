// A Shadow's crown smoke (`puffs::CROWN`): thin dark streams rising from the head, each stream of
// its balls bent as it rises, more the higher it is, and worn into strands as it ages. The world's
// smoke (`smoke.wgsl`) and a preview's (`preview_crown.wgsl`) march it; each gives its balls
// through `crown_ball` (centre and reach), `crown_weight` and `crown_age`, and its noise through
// `smoke_value` and `smokes_fbm3`.

// How thick it is (its extinction a metre over its balls' density). How fast its bends rise
// (metres a second) and how far apart they are along it (a metre), how far it sways at the head and
// at the top (metres), its noise's cells (a metre) and how much longer along the rise, how much of it
// is worn at the head and at the top, and its strands' sharpness and gain; and how long (metres) a
// step through it may be, to its most steps.
const CROWN_THICK: f32 = 0.8;
const CROWN_RISE: f32 = 0.3;
const CROWN_BENDS: f32 = 9.0;
const CROWN_SWAY: vec2<f32> = vec2<f32>(0.003, 0.09);
const CROWN_CELLS: f32 = 60.0;
const CROWN_STRETCH: f32 = 0.2;
const CROWN_WORN: vec2<f32> = vec2<f32>(0.3, 1.0);
const CROWN_STRANDS: vec2<f32> = vec2<f32>(4.0, 3.2);
const CROWN_STEP: f32 = 0.012;
const CROWN_STEPS: i32 = 32;

// How far a crown's stream sways where its balls are `aged` (0 to 1 of their lives), metres.
fn crown_sway(aged: f32) -> f32 {
    return mix(CROWN_SWAY.x, CROWN_SWAY.y, aged * aged);
}

// How far past its reach a crown's ball of age `age` is found by a bent stream: a view's mean age
// is a little older than its youngest ball's.
fn crown_grow(age: f32) -> f32 {
    return crown_sway(min(age + 0.2, 1.0));
}

// A crown's balls at `x`: their strength (x), its reach-weighed density (y) and their mean age (z).
fn crown_balls(x: vec3<f32>, near: ptr<function, array<u32, SMOKES_NEAR>>, n_near: u32) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    for (var k = 0u; k < n_near; k++) {
        let j = (*near)[k];
        let b = crown_ball(j);
        let o = x - b.xyz;
        let s2 = dot(o, o) / (b.w * b.w);
        if (s2 < 1.0) {
            let w = crown_weight(j) * (1.0 - s2) * (1.0 - s2);
            out += vec3<f32>(w, w / b.w, w * crown_age(j));
        }
    }
    return vec3<f32>(out.xy, out.z / max(out.x, 1e-4));
}

// A crown's smoke at `x`, its extinction a metre, its noise laid out from `centre` (where its body
// stands) at `time`: its streams bent as they rise, by as much as `aged` (the mean age of the balls
// the view crosses, found once for the view: it rises little across a thin stream), and worn into
// strands.
fn crown_at(x: vec3<f32>, centre: vec3<f32>, seed: f32, time: f32, aged: f32,
            near: ptr<function, array<u32, SMOKES_NEAR>>, n_near: u32) -> f32 {
    let r = x - centre;
    let z = (r.z - time * CROWN_RISE) * CROWN_BENDS;
    let bend = vec2<f32>(smoke_value(vec3<f32>(r.xy * 12.0, z)),
                         smoke_value(vec3<f32>(r.yx * 12.0 + 7.3, z + 3.1))) - 0.5;
    // A ball's reach is a few centimetres: the bend reaches further, so the balls are found again.
    let at = x + vec3<f32>(bend * 2.0 * crown_sway(aged), 0.0);
    let b = crown_balls(at, near, n_near);
    if (b.x <= 1e-4) {
        return 0.0;
    }
    let q = at - centre - vec3<f32>(0.0, 0.0, time * CROWN_RISE);
    let n = smokes_fbm3(vec3<f32>(q.xy * CROWN_CELLS, q.z * CROWN_CELLS * CROWN_STRETCH) + seed);
    // Soft across its stream as its balls are, worn into strands the older it is.
    let worn = mix(CROWN_WORN.x, CROWN_WORN.y, b.z);
    let strand = pow(1.0 - abs(2.0 * n - 1.0), CROWN_STRANDS.x) * CROWN_STRANDS.y;
    return CROWN_THICK * mix(1.0, strand, worn) * b.y;
}
