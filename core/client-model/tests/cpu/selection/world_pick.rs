//! Which world objects the object-found handler takes: the interface-hidden ones (lava and acid
//! hotspots, spell bolts) are refused, and portals, doors, corpses, life stones, chests, creatures
//! and items on the ground are not.
//! Fixture: synthetic weenies with the End-of-Retail world database's item types and bitfields.

use pyreal_client_model::World;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type};

/// A world holding one known weenie of each `(id, item type, bitfield)`.
fn world(objects: &[(ObjectId, u32, u32)]) -> World {
    let mut w = World::new();
    for &(id, obj_type, bits) in objects {
        let mut it = pyreal_client_model::Weenie::new(id);
        it.valid = true;
        it.has_phys_obj = true;
        it.pwd.obj_type = obj_type;
        it.pwd.bitfield = bits;
        w.tables.weenies.insert(id, it);
    }
    w
}

#[test]
fn interface_hidden_objects_are_refused() {
    // "Boiling Magma", "Mag-Ma!" and "Acid" hotspots, a spell bolt, and a hidden "Guardian" door.
    let hotspot = bitfield::STUCK | bitfield::UI_HIDDEN;
    let refused = [
        (ObjectId(0x7A9B_4001), item_type::MISC, hotspot),
        (ObjectId(0x7A9B_4002), item_type::MISC, hotspot),
        (ObjectId(0x7A9B_4003), item_type::MISC, hotspot),
        (ObjectId(0x8000_0001), item_type::MISC, bitfield::UI_HIDDEN),
        (
            ObjectId(0x7A9B_4004),
            item_type::MISC,
            bitfield::DOOR | bitfield::UI_HIDDEN,
        ),
    ];
    let w = world(&refused);
    for (id, ..) in refused {
        assert!(!w.found_object_accepted(id), "{id:?} is refused");
    }
    assert!(!w.found_object_accepted(ObjectId(0)), "nothing");
    assert!(
        !w.found_object_accepted(ObjectId(0x8000_0099)),
        "an unknown weenie"
    );
}

#[test]
fn portals_doors_corpses_lifestones_chests_creatures_and_ground_items_are_taken() {
    let taken = [
        (ObjectId(0x7A9B_4010), item_type::PORTAL, bitfield::STUCK),
        (
            ObjectId(0x7A9B_4011),
            item_type::MISC,
            bitfield::STUCK | bitfield::DOOR,
        ),
        (
            ObjectId(0x8000_0010),
            item_type::CONTAINER,
            bitfield::OPENABLE | bitfield::CORPSE,
        ),
        (ObjectId(0x7A9B_4012), item_type::LIFESTONE, bitfield::STUCK),
        (
            ObjectId(0x7A9B_4013),
            item_type::CONTAINER,
            bitfield::OPENABLE | bitfield::STUCK,
        ),
        (
            ObjectId(0x8000_0011),
            item_type::CREATURE,
            bitfield::ATTACKABLE,
        ),
        (ObjectId(0x8000_0012), item_type::CREATURE, bitfield::STUCK),
        (ObjectId(0x8000_0013), item_type::MELEE_WEAPON, 0),
        // Bit 31 is not the hidden flag.
        (ObjectId(0x8000_0014), item_type::MISC, 0x8000_0000),
    ];
    let w = world(&taken);
    for (id, ..) in taken {
        assert!(w.found_object_accepted(id), "{id:?} is taken");
    }
}
