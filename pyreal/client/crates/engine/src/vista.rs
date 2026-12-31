//! Rooms seen through a pane (`shaders/vista.wgsl`): a pack's vista laid in the material table as
//! rows its shader reads, after the pane's own record.

use pyreal_art_pack::vista::{Cover, Vista};

use crate::asset::material::{MaterialRecord, NO_TEXTURE};

/// A row holding no picture and no kind, so nothing else reads it as a surface.
fn row(base_color: [f32; 4], emissive: [f32; 4], rest: [f32; 3]) -> MaterialRecord {
    MaterialRecord {
        base_color,
        emissive,
        textures: [NO_TEXTURE; 6],
        roughness: rest[0],
        metal: rest[1],
        alpha_cutoff: rest[2],
        ..MaterialRecord::default()
    }
}

/// A tint of 0 to 2 a part, eight bits each, in the whole numbers a float holds exactly.
fn packed(tint: [f32; 3]) -> f32 {
    let [r, g, b] = tint.map(|c| (c.clamp(0.0, 2.0) * 127.5).round());
    r + g * 256.0 + b * 65536.0
}

/// `n` as the shader's float; a vista's counts are small.
#[allow(clippy::cast_precision_loss)]
fn count(n: usize) -> f32 {
    n as f32
}

/// The rows `v` is drawn from, as `vista.wgsl` reads them.
#[must_use]
pub fn rows(v: &Vista) -> Vec<MaterialRecord> {
    let r = &v.room;
    let tile = |c: &Cover| f32::from(c.tile);
    let counts = v.tiles.len() + 32 * v.solids.len() + 1024 * v.lights.len();
    let [red, green, blue] = v.ambient;
    let mut out = vec![
        row(
            v.pane,
            [r.width * 0.5, r.floor, r.ceiling, r.eaves],
            [r.ridge * 0.5, r.depth, count(counts)],
        ),
        row(
            [red, green, blue, tile(&r.walls)],
            [
                packed(r.walls.tint),
                tile(&r.ground),
                packed(r.ground.tint),
                v.brightness,
            ],
            [0.0; 3],
        ),
    ];
    out.extend(
        v.tiles
            .iter()
            .map(|t| row(t.rect, [t.size[0], t.size[1], 0.0, 0.0], [0.0; 3])),
    );
    out.extend(v.solids.iter().map(|s| {
        let ([x, y, z], [w, h, d]) = (s.at, s.size);
        row(
            [x, y, z, s.turn.to_radians()],
            [w * 0.5, h, d * 0.5, s.taper],
            [
                if s.crystal { -1.0 } else { tile(&s.cover) },
                packed(s.cover.tint),
                0.0,
            ],
        )
    }));
    out.extend(v.lights.iter().map(|l| {
        let ([x, y, z], [r, g, b]) = (l.at, l.colour);
        row(
            [x, y, z, l.soft],
            [r, g, b, l.beat],
            [
                l.air,
                f32::from(u8::from(l.shadows) + 2 * u8::from(l.shaft)),
                0.0,
            ],
        )
    }));
    out
}
