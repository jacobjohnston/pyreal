//! The spellbook's Components tab and the bots on one character: Auto-Buff counts its rounds from
//! the same carried counts the tab shows and the same burn figures the component table gives.

use pyreal_client_model::magic::{ComponentBase, ComponentCatalogue, SPELL_COMPONENTS_REQUIRED};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

const WAND: u32 = 0x5000_0101;
const HELD: u32 = 0x0100_0000;
const TYPE_SPELL_COMPONENTS: u32 = 0x0000_1000;

/// The scripted spells' power components: Lead Scarab (level I) and Platinum Scarab (level VII).
const LEAD: (u32, u32) = (1, 691);
const PLATINUM: (u32, u32) = (0x70, 7299);

fn wand() -> ScriptedObject {
    ScriptedObject {
        id: WAND,
        name: "Bone Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(HELD),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

/// A stack of `n` of component `wcid` brought into the pack, as the server's messages do.
fn carry(run: &mut PluginRun, id: u32, wcid: u32, name: &str, n: u16) {
    let w = run.world_mut();
    let mut it = pyreal_client_model::Weenie::new(ObjectId(id));
    it.pwd = pyreal_protocol::types::PublicWeenieDesc {
        name: name.to_owned(),
        wcid,
        obj_type: TYPE_SPELL_COMPONENTS,
        stack_size: Some(n),
        container_id: Some(ObjectId(SCRIPTED_PLAYER)),
        ..pyreal_protocol::types::PublicWeenieDesc::default()
    };
    it.valid = true;
    w.tables.weenies.insert(ObjectId(id), it);
    w.server_says_move_item(
        ObjectId(id),
        ObjectId(SCRIPTED_PLAYER),
        0,
        ObjectId(0),
        0,
        true,
        &mut pyreal_client_model::NullSink,
    );
}

/// The Standard profile's three spells on the scripted world, with component losses and their
/// formulas listed as the dats list them: Might of the Lugians (power 300) loses 0.15, Armor Self I
/// and Blade Protection Self I (power 1) 0.01.
fn with_losses(run: &mut PluginRun) {
    let w = run.world_mut();
    let mut table = (**w.magic.spell_table.as_ref().expect("a table")).clone();
    for (id, loss, scid) in [
        (2087, 0.15, PLATINUM.0),
        (1133, 0.01, LEAD.0),
        (2215, 0.01, LEAD.0),
    ] {
        let b = table.spells.get_mut(&id).expect("the spell");
        b.component_loss = loss;
        b.comps = vec![scid];
    }
    w.magic.spell_table = Some(std::sync::Arc::new(table));
}

#[test]
fn auto_buff_counts_rounds_from_what_the_components_tab_shows_and_the_tables_burn_figures() {
    let mut run = PluginRun::new();
    run.casts_land(true);
    run.scripted_world("Alba", vec![wand()]);
    run.set_skill("Creature Enchantment", 400);
    run.set_skill("Life Magic", 400);
    let w = run.world_mut();
    w.magic.catalogue = ComponentCatalogue::new(
        [LEAD, PLATINUM],
        [
            (
                LEAD.0,
                ComponentBase {
                    name: "Lead Scarab".into(),
                    category: 0,
                    icon: 0,
                    burn: pyreal_rules::magic::ten_thousandths(0.1),
                },
            ),
            (
                PLATINUM.0,
                ComponentBase {
                    name: "Platinum Scarab".into(),
                    category: 0,
                    icon: 0,
                    burn: pyreal_rules::magic::ten_thousandths(0.03),
                },
            ),
        ],
    );
    if let Some(q) = w.player_qualities_mut() {
        q.bools
            .get_or_insert_with(Default::default)
            .insert(SPELL_COMPONENTS_REQUIRED, true);
    }
    with_losses(&mut run);
    carry(&mut run, 0x8000_0001, LEAD.1, "Lead Scarab", 3);
    carry(&mut run, 0x8000_0002, PLATINUM.1, "Platinum Scarab", 2);
    // Each spell's formula as the client casts it: its power component alone.
    let w = run.world_mut();
    let table = w.magic.spell_table.clone().expect("a table");
    for (id, scid) in [(2087, PLATINUM.0), (1133, LEAD.0), (2215, LEAD.0)] {
        let f = w.spell_formula(&table.spells[&id]);
        assert_eq!(f[..2], [scid, 0], "spell {id}");
    }
    run.frame();

    // The tab: two Platinum Scarabs and three Lead Scarabs, with the table's burn figures.
    let tab = |run: &PluginRun, wcid: u32| {
        u32::try_from(run.components_tab_row(wcid).expect("a row").1.owned).expect("a count")
    };
    let (platinum, lead) = (tab(&run, PLATINUM.1), tab(&run, LEAD.1));
    assert_eq!((platinum, lead), (2, 3));
    let cat = &run.world_mut().magic.catalogue;
    let burn =
        |scid: u32| f64::from(cat.inq_spell_component_base(scid).expect("a base").burn) / 10_000.0;
    let (burn_platinum, burn_lead) = (burn(PLATINUM.0), burn(LEAD.0));
    // A round: Might burns a Platinum Scarab 0.15 x 0.03 x 300/400 = 0.003375 of the time, the
    // two level I spells a Lead Scarab 2 x 0.01 x 0.1 x 1/400 = 0.000005.
    let per_round_platinum = 0.15 * burn_platinum * 300.0 / 400.0;
    let per_round_lead = 2.0 * 0.01 * burn_lead / 400.0;
    let rounds = (f64::from(platinum) / per_round_platinum)
        .min(f64::from(lead) / per_round_lead)
        .floor();
    assert!((rounds - 592.0).abs() < 1e-9, "{rounds}");

    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(30.0);
    let status = run.host().automation().expect("engine").status();
    let row = status.feature(BotFeature::SelfBuff).expect("row");
    assert_eq!(
        row.report.doing.as_deref(),
        Some("Next is Might of the Lugians in 20 minutes.")
    );
    assert_eq!(
        row.report.supplies.as_deref(),
        Some("Components for about 592 more rounds.")
    );
    // Counting every component of every cast said 1: three Lead Scarabs for two casts a round.
    assert_eq!(platinum.min(lead / 2), 1);
}
