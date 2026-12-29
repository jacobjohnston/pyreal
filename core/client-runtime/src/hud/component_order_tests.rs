//! The Components tab's order, over each era's own component table: by tier, as the table
//! numbers its components, and not by name.

use super::*;
use pyreal_client_model::{Weenie, World};

const PLAYER: ObjectId = ObjectId(0x5000_0001);

/// A player carrying one of every component in `store`'s table, and the rows the tab lists.
fn every_component(
    store: &pyreal_dat::RetailDatStore,
) -> Vec<pyreal_client_contract::ComponentCategory> {
    let mut world = World::new();
    world.player = Some(PLAYER);
    let mut me = Weenie::new(PLAYER);
    me.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
    world.tables.weenies.insert(PLAYER, me);
    let mut hud = Hud::new();
    hud.load_tables(store, &world);
    assert!(world.install_component_catalogue(&hud.component_catalogue));
    let mut inv = pyreal_client_model::objects::ObjectInventory::new(PLAYER);
    let scids: Vec<u32> = (1..=0xFFFF)
        .filter(|s| world.magic.catalogue.inq_spell_component_base(*s).is_some())
        .collect();
    for (i, scid) in scids.iter().enumerate() {
        let id = ObjectId(0x6000_0000 + u32::try_from(i).unwrap());
        let mut w = Weenie::new(id);
        w.pwd.wcid = world.magic.catalogue.scid_to_wcid(*scid);
        w.pwd.name = world
            .magic
            .catalogue
            .comp_name_from_wcid(w.pwd.wcid)
            .to_owned();
        w.pwd.obj_type = pyreal_rules::weenie::item_type::SPELL_COMPONENTS;
        w.pwd.stack_size = Some(1);
        w.pwd.container_id = Some(PLAYER);
        world.tables.weenies.insert(id, w);
        inv.items.push(id);
    }
    world.tables.inventories.insert(PLAYER, inv);
    world.initialize_spell_components();
    component_categories(&world)
}

fn names(rows: &[pyreal_client_contract::ComponentCategory], category: u32) -> Vec<&str> {
    rows.iter()
        .find(|c| c.category == category)
        .map(|c| c.rows.iter().map(|r| r.name.as_str()).collect())
        .unwrap_or_default()
}

/// Each era's files as a world opens them, an older set reading the component map from the
/// later files beside it.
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

/// Scarabs run up the tiers, Lead to Pyreal, then each era's later ones in the order they came.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn scarabs_list_by_tier_in_every_era() {
    let first = [
        "Lead Scarab",
        "Iron Scarab",
        "Copper Scarab",
        "Silver Scarab",
        "Gold Scarab",
    ];
    for (era, store) in stores() {
        let rows = every_component(&store);
        let later: &[&str] = match era {
            "End of Retail" => &[
                "Diamond Scarab",
                "Platinum Scarab",
                "Dark Scarab",
                "Mana Scarab",
            ],
            "2005" => &["Diamond Scarab", "Platinum Scarab"],
            _ => &[],
        };
        let mut want = first.to_vec();
        want.push("Pyreal Scarab");
        want.extend_from_slice(later);
        assert_eq!(names(&rows, 0), want, "{era}");
    }
}

/// The other kinds keep the table's order too: tapers through the rainbow with the Prismatic
/// Taper last, and herbs as the table numbers them.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn tapers_and_herbs_keep_the_table_s_order() {
    for (era, store) in stores() {
        let rows = every_component(&store);
        let mut tapers = vec![
            "Red Taper",
            "Pink Taper",
            "Orange Taper",
            "Yellow Taper",
            "Green Taper",
            "Turquoise Taper",
            "Blue Taper",
            "Indigo Taper",
            "Violet Taper",
            "Brown Taper",
            "White Taper",
            "Grey Taper",
        ];
        if era != "1999" {
            tapers.push("Prismatic Taper");
        }
        assert_eq!(names(&rows, 5), tapers, "{era}");
        assert_eq!(
            names(&rows, 1)[..3],
            ["Hyssop", "Mandrake", "Saffron"],
            "{era}"
        );
        // Every row of every kind is listed, each kind in rising tier.
        for c in &rows {
            assert!(
                c.rows.windows(2).all(|w| w[0].tier < w[1].tier),
                "{era} {}",
                c.category
            );
        }
    }
}

/// A pea follows its component: the peas run in the order of the kinds and of the components
/// they split into, so the Prismatic Taper Pea comes after the Grey Taper Pea.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn peas_follow_their_components() {
    for (era, store) in stores() {
        let rows = every_component(&store);
        let peas: Vec<&str> = names(&rows, 6)
            .into_iter()
            .map(|n| n.strip_suffix(" Pea").unwrap_or(n))
            .collect();
        if era == "1999" {
            assert!(peas.is_empty(), "peas came with Hollow Victory");
            continue;
        }
        let kinds: Vec<&str> = (0..6)
            .flat_map(|c| names(&rows, c))
            .filter(|n| peas.contains(n))
            .collect();
        assert_eq!(peas, kinds, "{era}");
        assert_eq!(peas.first(), Some(&"Lead Scarab"), "{era}");
    }
}

/// A player in `store`'s world carrying one Lead Scarab, and the rows the tab lists with its
/// Show All Components box ticked.
fn world_list(
    store: &pyreal_dat::RetailDatStore,
) -> Vec<pyreal_client_contract::ComponentCategory> {
    let mut world = World::new();
    world.player = Some(PLAYER);
    let mut me = Weenie::new(PLAYER);
    me.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
    world.tables.weenies.insert(PLAYER, me);
    let mut hud = Hud::new();
    hud.load_tables(store, &world);
    assert!(world.install_component_catalogue(&hud.component_catalogue));
    let id = ObjectId(0x6000_0000);
    let mut w = Weenie::new(id);
    w.pwd.wcid = LEAD_SCARAB;
    w.pwd.name = "Lead Scarab".into();
    w.pwd.obj_type = pyreal_rules::weenie::item_type::SPELL_COMPONENTS;
    w.pwd.stack_size = Some(7);
    w.pwd.container_id = Some(PLAYER);
    world.tables.weenies.insert(id, w);
    let mut inv = pyreal_client_model::objects::ObjectInventory::new(PLAYER);
    inv.items.push(id);
    world.tables.inventories.insert(PLAYER, inv);
    world.initialize_spell_components();
    world_component_categories(&world)
}

const LEAD_SCARAB: u32 = 691;

/// With the box ticked the tab lists each era's own table, less the entries no player could
/// hold, and a later era only adds to an earlier one's list.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn each_era_lists_its_whole_component_table() {
    let mut earlier: Vec<String> = Vec::new();
    for (era, store) in stores().into_iter().rev() {
        let rows = world_list(&store);
        assert_eq!(
            rows.iter().map(|c| c.category).collect::<Vec<_>>(),
            (0..7).collect::<Vec<_>>(),
            "{era}: the seven kinds in order"
        );
        let all: Vec<&pyreal_client_contract::ComponentRow> =
            rows.iter().flat_map(|c| c.rows.iter()).collect();
        let want = match era {
            "End of Retail" => 157,
            "2005" => 155,
            _ => 74,
        };
        assert_eq!(all.len(), want, "{era}");
        let mut wcids: Vec<u32> = all.iter().map(|r| r.wcid).collect();
        wcids.sort_unstable();
        wcids.dedup();
        assert_eq!(wcids.len(), all.len(), "{era}: each component once");
        for gone in [
            "Moo Juice",
            "Nightshade",
            "Soulweed",
            "Shadowroot",
            "Bottled Rage",
            "Essence of Kemeroi",
        ] {
            assert!(all.iter().all(|r| r.name != gone), "{era}: {gone}");
        }
        for r in &all {
            let carried = if r.wcid == LEAD_SCARAB { 7 } else { 0 };
            assert_eq!(r.owned, carried, "{era} {}", r.name);
            assert!(!r.name.is_empty() && r.icon.is_some(), "{era} {}", r.wcid);
        }
        for c in &rows {
            assert!(
                c.rows.windows(2).all(|w| w[0].tier <= w[1].tier),
                "{era} {}: by tier",
                c.category
            );
        }
        let names: Vec<String> = all.iter().map(|r| r.name.clone()).collect();
        for n in &earlier {
            assert!(names.contains(n), "{era} keeps {n}");
        }
        assert!(
            names.len() > earlier.len(),
            "{era} adds to the one before it"
        );
        earlier = names;
    }
}

/// The Mana Scarab's class and icon, as End of Retail servers and files have them.
const MANA_SCARAB: u32 = 37155;
const MANA_SCARAB_ICON: u32 = 0x0600_67A5;

/// Mana Scarabs carried are listed with their name, icon, count and wanted count, and listed at
/// 0 when none are; an era without them has no row for them.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads all three dat sets: --features retail-dats"
)]
fn mana_scarabs_are_listed_where_the_era_has_them() {
    for (era, store) in stores() {
        let has_them = era == "End of Retail";
        let none = world_list(&store);
        let row = none
            .iter()
            .flat_map(|c| c.rows.iter())
            .find(|r| r.wcid == MANA_SCARAB);
        assert_eq!(row.map(|r| r.owned), has_them.then_some(0), "{era}");
        if !has_them {
            continue;
        }
        let mut world = World::new();
        world.player = Some(PLAYER);
        let mut me = Weenie::new(PLAYER);
        me.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
        world.tables.weenies.insert(PLAYER, me);
        let mut hud = Hud::new();
        hud.load_tables(&store, &world);
        assert!(world.install_component_catalogue(&hud.component_catalogue));
        let mut inv = pyreal_client_model::objects::ObjectInventory::new(PLAYER);
        for (id, stack) in [(0x6000_0000, 100), (0x6000_0001, 23)] {
            let id = ObjectId(id);
            let mut w = Weenie::new(id);
            w.pwd.wcid = MANA_SCARAB;
            w.pwd.name = "Mana Scarab".into();
            w.pwd.obj_type = pyreal_rules::weenie::item_type::SPELL_COMPONENTS;
            w.pwd.stack_size = Some(stack);
            w.pwd.container_id = Some(PLAYER);
            world.tables.weenies.insert(id, w);
            inv.items.push(id);
        }
        world.tables.inventories.insert(PLAYER, inv);
        world.initialize_spell_components();
        world.player_system.set_desired_comp_level(MANA_SCARAB, 200);
        for list in [
            component_categories(&world),
            world_component_categories(&world),
        ] {
            let rows: Vec<_> = list
                .iter()
                .flat_map(|c| c.rows.iter().map(move |r| (c.category, r)))
                .filter(|(_, r)| r.wcid == MANA_SCARAB)
                .collect();
            assert_eq!(rows.len(), 1, "one row for both stacks");
            let (category, r) = rows[0];
            assert_eq!((category, r.name.as_str()), (0, "Mana Scarab"));
            assert_eq!((r.owned, r.desired), (123, 200));
            assert_eq!(r.icon.map(|i| i.0), Some(MANA_SCARAB_ICON));
        }
    }
}
