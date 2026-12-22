//! Why a spell bar slot dims, over each era's own spell and component tables.

use super::*;
use pyreal_client_contract::spellbook::SpellUnready;
use pyreal_client_contract::view::GameView;
use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const TARGET: ObjectId = ObjectId(0x8000_0001);
const FOCI: ObjectId = ObjectId(0x5000_0002);
const WAR_MAGIC: u32 = 0x22;
/// `AugmentationInfusedWarMagic`.
const INFUSED_WAR: u32 = 0x129;
/// The War Magic focus, Foci of Strife.
const FOCI_OF_STRIFE: u32 = 15271;

/// A player with War Magic at 100 who must carry components, over `store`'s tables.
fn ready(store: &pyreal_dat::RetailDatStore) -> (Hud, World) {
    use pyreal_protocol::types::qualities::Skill;
    let mut world = World::new();
    world.player = Some(PLAYER);
    world.player_system.account = "tester".into();
    let mut me = Weenie::new(PLAYER);
    me.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
    let mut q = pyreal_client_model::Qualities::new();
    q.set(
        StatKey::new(StatType::Skill, WAR_MAGIC),
        StatValue::Skill(Skill {
            sac: 2,
            init_level: 100,
            ..Skill::default()
        }),
    );
    q.set(
        StatKey::new(
            StatType::Bool,
            pyreal_client_model::magic::SPELL_COMPONENTS_REQUIRED,
        ),
        StatValue::Bool(true),
    );
    me.qualities = Some(q);
    world.tables.weenies.insert(PLAYER, me);
    world.tables.inventories.insert(
        PLAYER,
        pyreal_client_model::objects::ObjectInventory::new(PLAYER),
    );
    world.tables.weenies.insert(TARGET, Weenie::new(TARGET));
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.load_tables(store, &world);
    world.magic.spell_table = hud.spell_table.clone().map(std::sync::Arc::new);
    world.magic.school_pack_wcid = hud.school_pack_wcid.iter().copied().collect();
    assert!(world.install_component_catalogue(&hud.component_catalogue));
    (hud, world)
}

/// The spell named `name` in the world's table.
fn spell(hud: &Hud, name: &str) -> u32 {
    hud.spell_table
        .as_ref()
        .and_then(|t| t.spells.iter().find(|(_, b)| b.name == name))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("{name} is in the spell table"))
}

/// Put one of each of these components in the player's pack, and `foci` in a side pack.
fn carry(world: &mut World, scids: &[u32], foci: Option<u32>) {
    let mut inv = pyreal_client_model::objects::ObjectInventory::new(PLAYER);
    for (i, scid) in scids.iter().enumerate() {
        let id = ObjectId(0x6000_0000 + u32::try_from(i).unwrap());
        let mut w = Weenie::new(id);
        w.pwd.wcid = world.magic.catalogue.scid_to_wcid(*scid);
        w.pwd.obj_type = pyreal_rules::weenie::item_type::SPELL_COMPONENTS;
        w.pwd.stack_size = Some(10);
        w.pwd.container_id = Some(PLAYER);
        world.tables.weenies.insert(id, w);
        inv.items.push(id);
    }
    if let Some(wcid) = foci {
        let mut w = Weenie::new(FOCI);
        w.pwd.wcid = wcid;
        w.pwd.container_id = Some(PLAYER);
        world.tables.weenies.insert(FOCI, w);
        inv.containers.push(FOCI);
    }
    world.tables.inventories.insert(PLAYER, inv);
    world.magic.components = Default::default();
    world.initialize_spell_components();
}

/// The SCIDs of a formula's components.
fn components(formula: [u32; 8]) -> Vec<u32> {
    formula.into_iter().filter(|c| *c != 0).collect()
}

fn unready(hud: &Hud, world: &World, id: u32) -> Option<SpellUnready> {
    HudView { hud, world }.spell_unready(id)
}

/// Each era's files as a world opens them: an older set reads what it lacks, the component and
/// focus maps among them, from the later files beside it.
fn stores() -> Vec<(&'static str, pyreal_dat::RetailDatStore)> {
    let later = pyreal_dat::testing::dat_dir();
    let older = |dir: Option<std::path::PathBuf>| {
        pyreal_dat::RetailDatStore::open_classic_with_modern(&dir.expect("the older dats"), &later)
            .expect("the older dats open beside the later ones")
    };
    vec![
        ("End of Retail", pyreal_dat::testing::open_store_or_fail()),
        ("2005", older(pyreal_dat::testing::classic_dat_dir())),
        ("1999", older(pyreal_dat::testing::launch_dat_dir())),
    ]
}

/// A spell whose components the player lacks dims and names the first one missing; carrying
/// the whole formula lights it, and so does a world that requires no components.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn a_missing_component_dims_a_spell_and_names_it() {
    for (era, store) in stores() {
        let (hud, mut world) = ready(&store);
        let bolt = spell(&hud, "Flame Bolt I");
        let base = hud.spell_table.as_ref().unwrap().spells[&bolt].clone();
        let needed = components(world.spell_formula(&base));
        assert!(needed.len() >= 3, "{era}: {needed:?}");
        let first = hud
            .component_catalogue
            .inq_spell_component_base(needed[0])
            .map(|b| b.name.clone())
            .unwrap();
        assert_eq!(first, "Lead Scarab", "{era}");
        assert_eq!(
            unready(&hud, &world, bolt),
            Some(SpellUnready::MissingComponent(Some(first.clone()))),
            "{era}"
        );
        assert_eq!(
            SpellUnready::MissingComponent(Some(first)).sentence(),
            "A required spell component is missing: Lead Scarab."
        );
        // All but the last, which a formula may name twice: that one is named.
        let drop = *needed.last().unwrap();
        let kept: Vec<u32> = needed.iter().copied().filter(|c| *c != drop).collect();
        carry(&mut world, &kept, None);
        let last = hud
            .component_catalogue
            .inq_spell_component_base(drop)
            .map(|b| b.name.clone());
        assert_eq!(
            unready(&hud, &world, bolt),
            Some(SpellUnready::MissingComponent(last)),
            "{era}"
        );
        carry(&mut world, &needed, None);
        assert_eq!(unready(&hud, &world, bolt), None, "{era}");
        // A world that asks for no components never dims for them.
        carry(&mut world, &[], None);
        world.player_qualities_mut().unwrap().set(
            StatKey::new(
                StatType::Bool,
                pyreal_client_model::magic::SPELL_COMPONENTS_REQUIRED,
            ),
            StatValue::Bool(false),
        );
        assert_eq!(unready(&hud, &world, bolt), None, "{era}");
    }
}

/// A focus stands in for a spell's herbs and tapers from 2002's Castling on: the scarab and
/// prismatic tapers are then enough. A 1999 world has no focus to carry.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn a_focus_stands_in_for_a_spell_s_components() {
    for (era, store) in stores() {
        let (hud, mut world) = ready(&store);
        let bolt = spell(&hud, "Flame Bolt I");
        let base = hud.spell_table.as_ref().unwrap().spells[&bolt].clone();
        let plain = pyreal_client_model::magic::decrypt_formula(&base.raw_comps, base.comp_key);
        let scarab_and_tapers = components(pyreal_rules::magic::scarab_only_formula(&plain));
        if era == "1999" {
            continue;
        }
        assert_eq!(world.school_of_magic_to_wcid(1), FOCI_OF_STRIFE, "{era}");
        carry(&mut world, &scarab_and_tapers, None);
        assert!(
            matches!(
                unready(&hud, &world, bolt),
                Some(SpellUnready::MissingComponent(_))
            ),
            "{era}: the scarab and tapers alone are not enough"
        );
        carry(&mut world, &scarab_and_tapers, Some(FOCI_OF_STRIFE));
        assert_eq!(unready(&hud, &world, bolt), None, "{era}");
        // The focus of another school does nothing for a War spell.
        let life = world.school_of_magic_to_wcid(2);
        carry(&mut world, &scarab_and_tapers, Some(life));
        assert!(unready(&hud, &world, bolt).is_some(), "{era}");
    }
}

/// The Infused War Magic augmentation does what the focus does, without one carried.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_infused_augmentation_stands_in_for_the_focus() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let (hud, mut world) = ready(&store);
    let bolt = spell(&hud, "Flame Bolt I");
    let base = hud.spell_table.as_ref().unwrap().spells[&bolt].clone();
    let plain = pyreal_client_model::magic::decrypt_formula(&base.raw_comps, base.comp_key);
    carry(
        &mut world,
        &components(pyreal_rules::magic::scarab_only_formula(&plain)),
        None,
    );
    assert!(unready(&hud, &world, bolt).is_some());
    world
        .player_qualities_mut()
        .unwrap()
        .set(StatKey::new(StatType::Int, INFUSED_WAR), StatValue::Int(1));
    assert_eq!(unready(&hud, &world, bolt), None);
}

/// A selected target past the spell's reach dims it once its components are carried; one within
/// reach, or the same target measured for another selection, does not.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn a_target_out_of_range_dims_a_targeted_spell() {
    use pyreal_client_contract::panels::spell_examine::spell_range;
    for (era, store) in stores() {
        let (mut hud, mut world) = ready(&store);
        let bolt = spell(&hud, "Flame Bolt I");
        let base = hud.spell_table.as_ref().unwrap().spells[&bolt].clone();
        let needed = components(world.spell_formula(&base));
        carry(&mut world, &needed, None);
        let range = spell_range(base.base_range_constant, base.base_range_mod, 100);
        assert!(range > 5.0 && range <= 75.0, "{era}: {range}");
        world.selected = Some(TARGET);
        hud.selected_reach = Some((TARGET, range - 0.5));
        assert_eq!(unready(&hud, &world, bolt), None, "{era}");
        hud.selected_reach = Some((TARGET, range + 0.5));
        assert_eq!(
            unready(&hud, &world, bolt),
            Some(SpellUnready::OutOfRange),
            "{era}"
        );
        assert_eq!(
            SpellUnready::OutOfRange.sentence(),
            "Your target is out of range."
        );
        // A measure of the last selection is not the new one's.
        world.selected = Some(ObjectId(0x8000_0002));
        assert_eq!(unready(&hud, &world, bolt), None, "{era}");
        // Missing components come first.
        world.selected = Some(TARGET);
        carry(&mut world, &[], None);
        assert!(
            matches!(
                unready(&hud, &world, bolt),
                Some(SpellUnready::MissingComponent(_))
            ),
            "{era}"
        );
    }
}

/// A spell cast on oneself never dims for range, however far the selection stands.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn a_spell_with_no_target_never_dims_for_range() {
    for (era, store) in stores() {
        let (mut hud, mut world) = ready(&store);
        let own = spell(&hud, "Strength Self I");
        let base = hud.spell_table.as_ref().unwrap().spells[&own].clone();
        assert_ne!(
            base.bitfield & pyreal_client_model::magic::spell_index::SELF_TARGETED,
            0,
            "{era}"
        );
        let needed = components(world.spell_formula(&base));
        carry(&mut world, &needed, None);
        world.selected = Some(TARGET);
        hud.selected_reach = Some((TARGET, 500.0));
        assert_eq!(unready(&hud, &world, own), None, "{era}");
    }
}
