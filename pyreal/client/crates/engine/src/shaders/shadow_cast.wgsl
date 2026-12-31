// The sun's shadow casters: every instance a cascade's cull kept, drawn into that cascade's
// quarter of the atlas. The visible entry says which cascade: each cascade's list follows the
// frame's, one list long.

struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) turn: f32,
    // Its level's crossfade code and the instance's hash ([`screened`]).
    @location(3) @interpolate(flat) fade: u32,
    // The share left out while it appears or vanishes ([`dissolved`]), and where on its model.
    @location(4) @interpolate(flat) appear: u32,
    @location(5) local: vec3<f32>,
    // An overlay's share of its surface (`overlay_kept`); 2 for anything else.
    @location(6) cover: f32,
    // `LEAF_CARD`, or none.
    @location(7) @interpolate(flat) hold: u32,
}

// The sun's bearing round an upright model's axis: a picture turned to it casts the model's
// outline, holding still as the eye moves.
fn sun_bearing(rows: array<vec4<f32>, 3>) -> f32 {
    let to = frame.sun_dir.xyz;
    let ax = vec3<f32>(rows[0].x, rows[1].x, rows[2].x);
    let ay = vec3<f32>(rows[0].y, rows[1].y, rows[2].y);
    return atan2(dot(to, ay) / max(dot(ay, ay), 1e-8), dot(to, ax) / max(dot(ax, ax), 1e-8));
}

@vertex
fn vs_shadow(v: VsIn, @builtin(instance_index) entry: u32) -> ShadowOut {
//#if natural-edges
    return caster(v, entry);
}

fn caster(v: VsIn, entry: u32) -> ShadowOut {
//#end
    let e = visible[entry];
    let inst = instances[e.x];
    let mode = (e.y >> 24u) & 0x7Fu;
    let m = billboard(array<vec4<f32>, 3>(inst.m0, inst.m1, inst.m2), mode);
    var local = v.position;
    var turn = 0.0;
    if (mode == IMPOSTOR_MODE) {
        turn = sun_bearing(m);
        local = facing(local, turn);
    } else if ((inst.sway & SKINNED) == 0u) {
        local = face_push(e.y & 0xFFFFu, local, oct_decode(v.normal), v.uv, v.extra);
    }
    var world = xform(m[0], m[1], m[2], local);
    if (inst.sway != 0u && (inst.sway & (SKINNED | APPEAR)) == 0u && (mode < 2u || mode == SHADOW_MODE)) {
        let s = unpack2x16float(inst.sway);
        let foot = vec3<f32>(m[0].w, m[1].w, m[2].w);
        let tall = s.y * length(vec3<f32>(m[0].z, m[1].z, m[2].z));
        world += sway_at(foot, v.position, v.position.z / max(s.y, 0.01), tall, frame.sun_light.w) * s.x;
    }
    if ((inst.sway & SKINNED) == 0u) {
        world += drawn_out(inst.sway, local, m);
    }
    let cascade = min(entry / frame.lists.x, 4u) - 1u;
    var out: ShadowOut;
    out.clip = frame.cascades[min(cascade, 3u)] * vec4<f32>(world, 1.0);
    out.uv = v.uv + fract(scroll_of(e.y) * frame.shore.z);
    out.material = e.y & 0xFFFFu;
    out.turn = turn;
    out.fade = fade_word(0u, (e.y >> 16u) & 0xFFu, e.x);
    out.appear = appear_share(inst.sway);
    out.local = v.position;
    out.cover = 2.0;
    out.hold = select(v.extra & LEAF_CARD, 0u, (inst.sway & SKINNED) != 0u);
    if ((inst.sway & SKINNED) == 0u && (v.extra2 & COVERAGE) != 0u) {
        out.cover = f32((v.extra2 >> 8u) & 255u) / 255.0;
    }
    return out;
}

//#if natural-edges
// A caster with rounded corners.
struct CornerCast {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) turn: f32,
    @location(3) @interpolate(flat) fade: u32,
    @location(4) @interpolate(flat) appear: u32,
    @location(5) local: vec3<f32>,
    @location(6) cover: f32,
    @location(7) @interpolate(flat) hold: u32,
    // Its polygon's rounded corners (`corner_list`), a metre of the sun's light in its model's own
    // frame, that metre's depth in the cascade, and the object's scale.
    @location(8) @interpolate(flat) corners: u32,
    @location(9) @interpolate(flat) light: vec4<f32>,
    @location(10) @interpolate(flat) grow: f32,
}

@vertex
fn vs_shadow_corner(v: VsIn, @builtin(instance_index) entry: u32, @builtin(vertex_index) index: u32) -> CornerCast {
    let c = caster(v, entry);
    var out = CornerCast(c.clip, c.uv, c.material, c.turn, c.fade, c.appear, c.local, c.cover, c.hold, 0u, vec4<f32>(0.0), 1.0);
    let inst = instances[visible[entry].x];
    if ((inst.sway & SKINNED) == 0u && (v.extra2 & CORNERED) != 0u) {
        out.corners = corner_list(index, v.extra, v.extra2);
        let down = -frame.sun_dir.xyz;
        let size = inst.m0.x * inst.m0.x + inst.m1.x * inst.m1.x + inst.m2.x * inst.m2.x;
        let cascade = min(entry / frame.lists.x, 4u) - 1u;
        out.light = vec4<f32>((inst.m0.xyz * down.x + inst.m1.xyz * down.y + inst.m2.xyz * down.z) / max(size, 1e-8),
                              1.0 / frame.cascade_depth[min(cascade, 3u)]);
        out.grow = sqrt(size);
    }
    return out;
}

//#end
// One cascade's quarter of the atlas cleared, when others are kept (shadows.rs `Turns`).
@vertex
fn vs_wipe(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 1.0, 1.0);
}

// The shelter map (weather.rs): what the shelter's cull kept, seen straight down, each point's
// depth its height down from the map's top. Leaves, cut-out cards and turning sprites are left
// out: from above they would print their outlines on the ground as hard-edged dry patches.
@vertex
fn vs_shelter(v: VsIn, @builtin(instance_index) entry: u32) -> @builtin(position) vec4<f32> {
    let e = visible[entry];
    let inst = instances[e.x];
    let flags = materials[e.y & 0xFFFFFFu].flags;
    let mode = (e.y >> 24u) & 0x7Fu;
    if ((flags & (M_CUTOUT | M_FOLIAGE | M_IMPOSTOR)) != 0u || (mode >= 2u && mode <= IMPOSTOR_MODE)) {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    let world = xform(inst.m0, inst.m1, inst.m2, v.position);
    let s = frame.shelter;
    return vec4<f32>((world.xy - s.xy) / s.z, clamp((s.w - world.z) / frame.rain.x, 0.0, 1.0), 1.0);
}

// Cut-out surfaces (leaves, fences) cut their shadows too.
@fragment
fn fs_shadow(in: ShadowOut) {
//#if natural-edges
    if (shadow_cut(in)) {
        discard;
    }
}

// The same for stone with rounded corners: the light passes what is rounded away and stops at the
// arc. The pipeline's bias never reaches a depth written here, so it is added.
@fragment
fn fs_shadow_corner(in: CornerCast) -> @builtin(frag_depth) f32 {
    let slope = max(abs(dpdx(in.clip.z)), abs(dpdy(in.clip.z)));
    if (shadow_cut(ShadowOut(in.clip, in.uv, in.material, in.turn, in.fade, in.appear, in.local, in.cover, in.hold))) {
        discard;
    }
    let met = corner_met(in.corners, in.local, in.light.xyz, 1e9, frame.corners.x / in.grow);
    if (met < 0.0) {
        discard;
    }
    return in.clip.z + met * in.light.w + 2.0 * slope;
}

// Whether a caster is cut away here.
fn shadow_cut(in: ShadowOut) -> bool {
    if (screened(in.clip.xy, in.fade) || dissolved(in.local, in.appear, in.clip.xy)
        || off_card(in.uv, in.hold)) {
        return true;
//#else
    if (screened(in.clip.xy, in.fade) || dissolved(in.local, in.appear, in.clip.xy)
        || off_card(in.uv, in.hold)) {
        discard;
//#end
    }
    let m = materials[in.material];
    // Retail's acid's lip, while the acid is not drawn as ooze.
    let lip = (m.views & VIEWS_LIP) != 0u && (m.flags & (M_IMPOSTOR | M_FACE)) == 0u && !has(F_OOZE);
    if (web_card_hidden(m.flags) || lip) {
//#if natural-edges
        return true;
//#else
        discard;
//#end
    }
    if ((m.flags & M_IMPOSTOR) != 0u && (m.flags & M_HAS_BASE) != 0u) {
        let at = impostor_uv(m, in.uv, in.turn, 0.5);
        // Cut at half the cutoff: a picture's blurred edges cast as densely as the shape's leaves.
        if (textureSampleLevel(textures[m.tex_base], samp_clamp, at.xy, 1.0).a < m.alpha_cutoff * 0.5) {
//#if natural-edges
            return true;
//#else
            discard;
//#end
        }
    } else if ((m.flags & M_CUTOUT) != 0u && (m.flags & M_HAS_BASE) != 0u) {
        let a = textureSampleLevel(textures[m.tex_base], samp_repeat, in.uv, 1.0).a * m.base_color.a;
        if (a < m.alpha_cutoff) {
//#if natural-edges
            return true;
//#else
            discard;
//#end
        }
    }
    // An overlay casts only where it covers, as it is drawn.
    if (in.cover < 1.0) {
        var h = 0.5;
        if ((m.flags & M_HAS_HEIGHT) != 0u) {
            h = textureSampleLevel(textures[m.tex_height], samp_repeat, in.uv, 1.0).r;
        }
        if (h * 0.85 + 0.075 <= 1.0 - in.cover) {
//#if natural-edges
            return true;
        }
    }
    return false;
//#else
            discard;
        }
    }
//#end
}
