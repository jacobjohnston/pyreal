//! A Whirling Blade's sheen: with the enhanced looks its blade is drawn as polished metal in its
//! own pictures ([`polish`]), so its gold shines: `gbuffer.wgsl` lights a bright band where its
//! mirror meets the horizon and a broad glint of the sun, sliding over its faces as it spins.
//! Its sparkles are retail's four-point glints, drawn as they are ([`sparkle`]).

use pyreal_primitives::DataId;

use crate::asset::material::{flags, MaterialDesc, SurfaceKind};

/// Retail's whirling blade, the one model every Whirling Blade spell throws.
pub const BLADES: [u32; 1] = [0x0100_1147];
/// How rough its polish is, and how much brighter its pictures are drawn toward what a metal
/// mirrors.
pub const ROUGHNESS: f32 = 0.07;
pub const BRIGHTEN: f32 = 1.9;

/// Retail's glints a Whirling Blade sparkles with as it flies and on impact.
pub const SPARKLES: [u32; 2] = [0x0100_10F5, 0x0100_10F9];

/// Whether `e` drawing picture `id` is a Whirling Blade's sparkles: its glints streamed or burst,
/// drawn as their pictures rather than as balls of light.
#[must_use]
pub fn sparkle(id: u32, e: &pyreal_animation::data::ParticleEmitterInfo) -> bool {
    SPARKLES.contains(&id)
        && (e.emitter_type & pyreal_animation::data::BIRTHRATE_PER_METER != 0
            || crate::spell_fire::burst(e))
}

/// Whether graphics object `gfx` is a whirling blade.
#[must_use]
pub fn is_blade(gfx: DataId) -> bool {
    BLADES.contains(&gfx.0)
}

/// `desc` drawn as polished metal: its pictures kept, brightened, smooth and wholly metal.
pub fn polish(desc: &mut MaterialDesc) {
    desc.kind = SurfaceKind::Metal;
    desc.metal = 1.0;
    desc.roughness = ROUGHNESS;
    desc.flags |= flags::POLISHED;
    for c in &mut desc.base_color[..3] {
        *c *= BRIGHTEN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_whirling_blade_is_polished() {
        assert!(is_blade(DataId(0x0100_1147)));
        assert!(!is_blade(DataId(0x0100_01EC)));
    }

    #[test]
    fn polish_makes_smooth_bright_metal_and_keeps_the_pictures() {
        let mut d = crate::asset::material::MaterialDesc {
            base_color: [1.0; 4],
            emissive: 0.0,
            roughness: 0.8,
            metal: 0.0,
            kind: SurfaceKind::Plain,
            flags: flags::HAS_BASE,
            base: None,
            normal: None,
            height: None,
            roughness_metal: None,
            occlusion: None,
            metal_map: None,
            clear_map: None,
            glow_map: None,
            clear: [0.0; 2],
            brighten: 1.0,
            face: None,
            eyes: None,
            projected: None,
            water: None,
            scroll: None,
            void: None,
        };
        polish(&mut d);
        assert_eq!(
            (d.kind, d.metal, d.roughness),
            (SurfaceKind::Metal, 1.0, ROUGHNESS)
        );
        assert!(d.flags & flags::POLISHED != 0 && d.flags & flags::HAS_BASE != 0);
        assert!(d.base_color[0] > 1.0 && (d.base_color[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn its_streamed_and_burst_glints_are_sparkles_and_nothing_else_is() {
        use pyreal_animation::data::{ParticleEmitterInfo, BIRTHRATE_PER_METER};
        let mut e = ParticleEmitterInfo {
            emitter_type: BIRTHRATE_PER_METER,
            ..ParticleEmitterInfo::default()
        };
        assert!(sparkle(0x0100_10F9, &e));
        assert!(!sparkle(0x0100_111A, &e), "another picture");
        e.emitter_type = 1;
        assert!(!sparkle(0x0100_10F5, &e), "an endless emitter by time");
        e.total_particles = 15;
        assert!(sparkle(0x0100_10F5, &e), "a burst");
    }
}
