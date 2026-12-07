//! Lamps alike in one place (a fixture placed twice) are sent as one, counted for each.

use glam::{Vec3, Vec4};
use pyreal_engine::lamps::{lamp_bytes, merge_copies, Flicker, Lamp, LampKind};
use pyreal_engine::renderer::source;

fn vent_lamp(object: u32, seed: u32) -> Lamp {
    Lamp {
        position: Vec3::new(10.0, 20.0, -16.4),
        colour: Vec3::new(0.0, 1.0, 0.0),
        candela: 4.0,
        range: 4.0,
        retail: Vec4::new(0.0, 100.0, 0.0, 4.0),
        intensity: 100.0,
        client: None,
        flicker: Flicker::Steady,
        shadows: true,
        cell: 3,
        kind: LampKind::Mood,
        object,
        flash: false,
        seed,
        held: false,
        line: Vec3::ZERO,
        copies: 1,
    }
}

#[test]
fn lamps_alike_in_one_place_are_one_counted_for_each() {
    let other = Lamp {
        position: Vec3::new(12.0, 20.0, -16.4),
        ..vent_lamp(9, 0)
    };
    let brighter = Lamp {
        candela: 8.0,
        ..vent_lamp(10, 0)
    };
    // A vent placed twice (two objects, their own seeds), another vent, and a lamp in the first
    // one's place that burns brighter.
    let merged = merge_copies(vec![vent_lamp(7, 11), vent_lamp(8, 12), other, brighter]);
    assert_eq!(merged.len(), 3);
    assert_eq!((merged[0].object, merged[0].copies), (7, 2));
    assert_eq!((merged[1].object, merged[1].copies), (9, 1));
    assert_eq!((merged[2].object, merged[2].copies), (10, 1));
    // Flickering lamps with their own seeds flicker apart: both kept.
    let flame = |object, seed| Lamp {
        flicker: Flicker::Flame,
        ..vent_lamp(object, seed)
    };
    assert_eq!(merge_copies(vec![flame(1, 5), flame(2, 6)]).len(), 2);
    assert_eq!(merge_copies(vec![flame(1, 5), flame(2, 5)])[0].copies, 2);

    // The count rides above the object's 24 bits, less one; a single lamp's word is its object's.
    let word = |l: &Lamp| {
        let b = lamp_bytes(l, 255, 0);
        u32::from_le_bytes([b[48], b[49], b[50], b[51]])
    };
    assert_eq!(word(&merged[0]), 7 | 1 << 24);
    assert_eq!(word(&merged[1]), 9);
}

/// The shaders read the count where the engine writes it, and count it wherever lamps are summed.
#[test]
fn the_shaders_count_a_lamps_copies() {
    let lighting = source::lighting();
    assert!(lighting.contains("return f32((l.object >> 24u) + 1u);"));
    assert!(lighting.contains("let copies = lamp_copies(l);"));
    assert!(source::probes().contains("lamp_copies(l)"));
}
