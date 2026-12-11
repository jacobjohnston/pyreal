//! Wear Patterns: faint stains stamped over the surfaces of dungeons and buildings, so their
//! repeating pictures look unevenly weathered (`weathering` in `gbuffer.wgsl`). Dungeons' rooms
//! take damp. Buildings' rooms take damp, wear, mildew, grime and scuffs; their outside walls
//! streaks, soot, grime and drips, top up, with splashes and rising damp at their foot; their roofs
//! lichen, grime, mildew and damp. What a surface is comes from the data: a room never seen from
//! outside is a dungeon's, one seen from outside a building's, a landblock's building its shell,
//! and a face of the shell looking up its roof. Each stamp's place, turn, size and stain come from
//! a hash of where it lies, so a place always looks the same.

use crate::asset::texture::{PixelLayout, TexturePixels};
use crate::Engine;

/// The dungeons' stain: damp patches, a dried water ring and spatter, its red how much it darkens.
/// Painted from noise by the Enhanced Environment pack's `generators/weathering.py` (seed 9100), CC0.
const DAMP: &[u8] = include_bytes!("../../../assets/wear-damp.png");

// The buildings' stains, from the same library (seed 9100 + kind + 100 (variant - 1)), CC0, four
// to a picture, each scaled so its 95th-percentile darkness is 0.9 (at most 2.5 times).
/// Rooms: damp-2 (seed 9200), damp-3 (9300), wear (9103), wear-3 (9303).
const INSIDE_A: &[u8] = include_bytes!("../../../assets/wear-inside-a.png");
/// Rooms: mildew-3 (9306), mildew-2 (9206), grime (9104), scuffs (9110).
const INSIDE_B: &[u8] = include_bytes!("../../../assets/wear-inside-b.png");
/// Outside walls: streaks (9101), streaks-4 (9401), soot-3 (9302), grime-2 (9204).
const OUTSIDE_A: &[u8] = include_bytes!("../../../assets/wear-outside-a.png");
/// Outside walls: drips (9107), drips-4 (9407), and at the foot splash (9108), rising (9109).
const OUTSIDE_B: &[u8] = include_bytes!("../../../assets/wear-outside-b.png");
/// Roofs: lichen-4 (9405), lichen-2 (9205), lichen-3 (9305), grime-3 (9304).
const ROOFS_A: &[u8] = include_bytes!("../../../assets/wear-roofs-a.png");
/// Roofs: grime-4 (9404), mildew-2 (9206), mildew-4 (9406), damp-4 (9400).
const ROOFS_B: &[u8] = include_bytes!("../../../assets/wear-roofs-b.png");

/// One kind of surface's stain: its pictures (a stain a channel), how much it darkens at its
/// darkest (as a black layer's opacity), the metres between its stamps, how many stains it holds,
/// whether it is upright and whether its last two lie at a wall's foot.
struct Wear {
    pictures: [Option<&'static [u8]>; 2],
    strength: f32,
    metres: f32,
    channels: u32,
    upright: bool,
    foot: bool,
}

impl Wear {
    /// Its flags in the renderer's row (`WEATHER_*` in `gbuffer.wgsl`).
    fn flags(&self) -> u32 {
        (u32::from(self.upright) * UPRIGHT)
            | (u32::from(self.foot) * FOOT)
            | ((self.channels - 1) << CHANNELS_SHIFT)
    }
}

/// The stains in the renderer's order: dungeons' rooms, buildings' rooms, outside walls, roofs.
const WEARS: [Wear; 4] = [
    Wear {
        pictures: [Some(DAMP), None],
        strength: 0.15,
        metres: 5.0,
        channels: 1,
        upright: false,
        foot: false,
    },
    Wear {
        pictures: [Some(INSIDE_A), Some(INSIDE_B)],
        strength: 0.2,
        metres: 4.0,
        channels: 8,
        upright: false,
        foot: false,
    },
    Wear {
        pictures: [Some(OUTSIDE_A), Some(OUTSIDE_B)],
        strength: 0.25,
        metres: 5.0,
        channels: 8,
        upright: true,
        foot: true,
    },
    Wear {
        pictures: [Some(ROOFS_A), Some(ROOFS_B)],
        strength: 0.25,
        metres: 5.0,
        channels: 8,
        upright: false,
        foot: false,
    },
];

/// The flag of a stain kept top up on walls (`WEATHER_UPRIGHT`).
const UPRIGHT: u32 = 1;
/// The flag of a stain whose last two lie at a wall's foot (`WEATHER_FOOT`).
const FOOT: u32 = 8;
/// Where a stain's channel count less one sits in its flags (`WEATHER_CHANNELS`).
const CHANNELS_SHIFT: u32 = 4;

/// Lays the stains over dungeons and buildings (`on`) or takes them off; their pictures are
/// uploaded once.
pub fn set(engine: &mut Engine, on: bool) {
    let slots = match engine.renderer.wear_slots {
        Some(slots) => slots,
        None if !on => return,
        None => {
            let mut slots = [0; 4];
            for (slot, wear) in slots.iter_mut().zip(&WEARS) {
                let mut made = [0; 2];
                for (m, picture) in made.iter_mut().zip(wear.pictures) {
                    let Some(picture) = picture else { continue };
                    let Some(s) = upload(engine, picture) else {
                        return;
                    };
                    *m = s;
                }
                // The shader finds the second picture's slot in the word's high half.
                if made.iter().any(|&m| m > 0xFFFF) {
                    return;
                }
                *slot = made[0] | (made[1] << 16);
            }
            engine.renderer.wear_slots = Some(slots);
            slots
        }
    };
    for ((row, wear), slot) in engine.renderer.weathering.iter_mut().zip(&WEARS).zip(slots) {
        let strength = if on { wear.strength } else { 0.0 };
        *row = (slot, strength, wear.metres, wear.flags());
    }
}

/// A stain picture uploaded and pinned; its slot.
fn upload(engine: &mut Engine, picture: &[u8]) -> Option<u32> {
    let (w, h, rgba) = pyreal_art_pack::images::decode_png(picture).ok()?;
    let slot = engine
        .materials
        .add_texture(&engine.gpu, &pixels(w, h, rgba))
        .ok()?;
    engine.materials.pin_texture(slot);
    Some(slot)
}

/// A stain picture's straight RGBA texels as data, with box-filtered mips.
#[must_use]
pub fn pixels(w: u32, h: u32, rgba: Vec<u8>) -> TexturePixels {
    let mut levels = vec![rgba];
    let (mut lw, mut lh) = (w.max(1), h.max(1));
    while lw > 1 || lh > 1 {
        let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
        let last = levels.last().cloned().unwrap_or_default();
        let at = |x: u32, y: u32, c: usize| {
            let i = ((y.min(lh - 1) * lw + x.min(lw - 1)) * 4) as usize + c;
            u32::from(last.get(i).copied().unwrap_or(0))
        };
        let mut next = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let sum = at(2 * x, 2 * y, c)
                        + at(2 * x + 1, 2 * y, c)
                        + at(2 * x, 2 * y + 1, c)
                        + at(2 * x + 1, 2 * y + 1, c);
                    next.push(u8::try_from((sum + 2) / 4).unwrap_or(u8::MAX));
                }
            }
        }
        levels.push(next);
        (lw, lh) = (nw, nh);
    }
    TexturePixels {
        width: w,
        height: h,
        layout: PixelLayout::Rgba8 { srgb: false },
        levels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stain_decodes_with_every_mip_and_clear_corners() {
        for wear in &WEARS {
            for (k, picture) in wear.pictures.iter().flatten().enumerate() {
                let (w, h, rgba) =
                    pyreal_art_pack::images::decode_png(picture).expect("the stain decodes");
                assert!(w == h && w.is_power_of_two() && w >= 512, "{w}x{h}");
                let p = pixels(w, h, rgba);
                assert_eq!(p.levels.len(), w.trailing_zeros() as usize + 1);
                assert_eq!(p.levels.last().map(Vec::len), Some(4));
                // Clear at its corners in every channel it uses, as every stamp must be.
                let used = (wear.channels as usize).saturating_sub(4 * k).min(4);
                assert!(p.levels[0][..used].iter().all(|&c| c == 0));
            }
        }
    }

    #[test]
    fn a_stain_holds_a_channel_for_each_of_its_stains() {
        assert_eq!(WEARS[0].flags(), 0);
        assert_eq!(WEARS[2].flags(), UPRIGHT | FOOT | (7 << CHANNELS_SHIFT));
        for w in &WEARS {
            let pictures = u32::try_from(w.pictures.iter().flatten().count()).unwrap_or(0);
            assert!((1..=4 * pictures).contains(&w.channels));
        }
    }
}
