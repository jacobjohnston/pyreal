//! The spellbook's Components tab and the bots on one character: Auto-Buff counts its rounds from
//! the same carried counts the tab shows and the same burn figures the component table gives.

use pyreal_assets::tables::SpellTable;
use pyreal_client_model::magic::{ComponentBase, ComponentCatalogue, SPELL_COMPONENTS_REQUIRED};
use pyreal_client_model::Request;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};
use pyreal_testkit::scripted_fights::ScriptedFights;

const WAND: u32 = 0x5000_0101;
const HELD: u32 = 0x0100_0000;
const TYPE_SPELL_COMPONENTS: u32 = 0x0000_1000;

/// The scripted spells' power components: Lead Scarab (level I) and Platinum Scarab (level VII).
const LEAD: (u32, u32) = (1, 691);
const PLATINUM: (u32, u32) = (0x70, 7299);
const HERB: (u32, u32) = (7, 765);
const TAPER: (u32, u32) = (0xBC, 20631);
const INFUSED_CREATURE_MAGIC: u32 = 0x126;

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
/// and Blade Protection Self I (power 1) 0.01. `more` changes the table further.
fn with_losses(run: &mut PluginRun, more: impl FnOnce(&mut SpellTable)) {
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
    more(&mut table);
    w.magic.spell_table = Some(std::sync::Arc::new(table));
}

/// The Standard profile's three spells known and castable, no component carried yet; what the
/// server says of needing components is `needed`.
fn a_caster(needed: Option<bool>) -> PluginRun {
    a_caster_among(PluginRun::new(), vec![wand()], needed, |_| {})
}

/// [`a_caster`] of `run`'s spells too, among `objects`.
fn a_caster_among(
    mut run: PluginRun,
    objects: Vec<ScriptedObject>,
    needed: Option<bool>,
    more: impl FnOnce(&mut SpellTable),
) -> PluginRun {
    run.casts_land(true);
    run.scripted_world("Alba", objects);
    run.set_skill("Creature Enchantment", 400);
    run.set_skill("Life Magic", 400);
    let w = run.world_mut();
    w.magic.catalogue = ComponentCatalogue::new(
        [LEAD, PLATINUM, HERB, TAPER],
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
            (
                HERB.0,
                ComponentBase {
                    name: "Amaranth".into(),
                    category: 1,
                    icon: 0,
                    burn: 0,
                },
            ),
            (
                TAPER.0,
                ComponentBase {
                    name: "Prismatic Taper".into(),
                    category: 5,
                    icon: 0,
                    burn: 0,
                },
            ),
        ],
    );
    if let Some(q) = w.player_qualities_mut() {
        let bools = q.bools.get_or_insert_with(Default::default);
        match needed {
            Some(on) => bools.insert(SPELL_COMPONENTS_REQUIRED, on),
            None => bools.remove(&SPELL_COMPONENTS_REQUIRED),
        };
    }
    with_losses(&mut run, more);
    run
}

fn buff_for(run: &mut PluginRun, secs: f64) {
    run.host()
        .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
    run.advance(secs);
}

fn casts(run: &PluginRun, spell: u32) -> usize {
    run.requests()
        .iter()
        .filter(|r| match r {
            Request::CastUntargetedSpell(m) => m.spell_id == spell,
            Request::CastTargetedSpell(m) => m.spell_id == spell,
            _ => false,
        })
        .count()
}

/// A server built on ACE says of components only when they are not needed.
#[test]
fn a_server_that_says_nothing_of_components_needs_them() {
    let mut run = a_caster(None);
    carry(&mut run, 0x8000_0001, LEAD.1, "Lead Scarab", 3);
    buff_for(&mut run, 30.0);
    assert_eq!(casts(&run, 2087), 0, "no Platinum Scarab is carried");
    assert!(casts(&run, 1133) > 0, "a Lead Scarab is");

    let mut run = a_caster(Some(false));
    buff_for(&mut run, 30.0);
    assert!(casts(&run, 2087) > 0, "not needed");
}

/// Rebuff pressed with no component in the pack: the chat names what is missing, with every Chat
/// Messages switch off.
#[test]
fn a_force_rebuff_without_components_names_them_in_the_chat() {
    let mut run = a_caster(None);
    buff_for(&mut run, 5.0);
    let before = run.printed().len();
    run.host()
        .set_automation_option(BotFeature::SelfBuff, "rebuff", "force");
    run.advance(5.0);
    let lines = run.printed()[before..].to_vec();
    assert_eq!(
        lines.first().map(String::as_str),
        Some("Starting a force rebuff."),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("You have run out of Lead Scarabs.")),
        "{lines:?}"
    );
    assert_eq!(
        lines.last().map(String::as_str),
        Some("The force rebuff is finished."),
        "{lines:?}"
    );
}

/// RynthAi's Out of components window: up with the first buff skipped, closed by OK, and gone with
/// Show No Components Warning off.
#[test]
fn a_buff_skipped_for_components_puts_up_the_warning_until_ok() {
    let up = |run: &mut PluginRun| run.host().automation().expect("engine").cast_warning_view();
    let mut run = a_caster(None);
    buff_for(&mut run, 5.0);
    let (spell, instead) = up(&mut run).expect("a warning");
    assert!(!spell.is_empty());
    assert_eq!(instead, "Auto-Buff skips it until you carry more.");
    run.host().close_cast_warning();
    run.advance(5.0);
    assert_eq!(up(&mut run), None);

    let mut run = a_caster(None);
    run.host()
        .set_automation_knob("chat.components_warning", "no");
    buff_for(&mut run, 5.0);
    assert_eq!(up(&mut run), None);
    // Turned on later, it tells of nothing old.
    run.host()
        .set_automation_knob("chat.components_warning", "yes");
    run.advance(5.0);
    assert_eq!(up(&mut run), None);

    let mut run = a_caster(None);
    buff_for(&mut run, 5.0);
    assert!(up(&mut run).is_some());
    run.advance(31.0);
    assert_eq!(up(&mut run), None, "it closes by itself");
}

/// Auto-Combat throws the bolt it carries the components of, with no try at the one it lacks.
#[test]
fn auto_combat_tries_no_bolt_whose_components_are_not_carried() {
    const BOLT_I: u32 = 27;
    const BOLT_VI: u32 = 85;
    let drudge = ScriptedObject {
        id: 0x8000_05F1,
        name: "Drudge Skulker".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((42.13, 33.60)),
        health: Some((60, 60)),
        ..ScriptedObject::default()
    };
    let bolts = [(BOLT_I, "Flame Bolt I", 1), (BOLT_VI, "Flame Bolt VI", 1)];
    let run = PluginRun::new()
        .with_fights(ScriptedFights::new(30))
        .with_spells(&bolts, true);
    let mut run = a_caster_among(run, vec![wand(), drudge], None, |table| {
        for (id, scarab) in [(BOLT_I, LEAD.0), (BOLT_VI, PLATINUM.0)] {
            let b = table.spells.get_mut(&id).expect("the spell");
            b.raw_comps = [scarab, 0, 0, 0, 0, 0, 0, 0];
            b.comps = vec![scarab];
        }
    });
    run.place_player(42.10, 33.60);
    run.set_skill("War Magic", 400);
    carry(&mut run, 0x8000_0001, LEAD.1, "Lead Scarab", 3);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Combat, true));
    run.advance(10.0);
    assert_eq!(casts(&run, BOLT_VI), 0, "no Platinum Scarab is carried");
    assert!(casts(&run, BOLT_I) > 0, "a Lead Scarab is");
}

/// A school infused while automation runs takes scarabs and Prismatic Tapers from then on.
#[test]
fn an_infusion_gained_changes_what_the_next_cast_takes() {
    let mut run = a_caster_among(PluginRun::new(), vec![wand()], None, |table| {
        let might = table.spells.get_mut(&2087).expect("the spell");
        // The account's own taper goes in the second place.
        might.raw_comps = [PLATINUM.0, HERB.0, HERB.0, 0, 0, 0, 0, 0];
        might.comps = vec![PLATINUM.0, HERB.0];
    });
    carry(&mut run, 0x8000_0002, PLATINUM.1, "Platinum Scarab", 2);
    carry(&mut run, 0x8000_0003, TAPER.1, "Prismatic Taper", 50);
    buff_for(&mut run, 30.0);
    assert_eq!(casts(&run, 2087), 0, "the herb is not carried");
    if let Some(q) = run.world_mut().player_qualities_mut() {
        q.ints
            .get_or_insert_with(Default::default)
            .insert(INFUSED_CREATURE_MAGIC, 1);
    }
    run.advance(60.0);
    assert!(casts(&run, 2087) > 0, "the scarab and tapers are");
}

#[test]
fn auto_buff_counts_rounds_from_what_the_components_tab_shows_and_the_tables_burn_figures() {
    let mut run = a_caster(Some(true));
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

/// The school of Creature Enchantment, its focus's class, and the carried focus and side pack.
const CREATURE_SCHOOL: u32 = 4;
const FOCI_OF_ENCHANTMENT: u32 = 15268;
const FOCUS: u32 = 0x8000_0010;
const SIDE_PACK: u32 = 0x8000_0011;

/// A character signing in: its scarabs are here, its side pack and its focus listed and still to
/// come. The Strength spells take an Amaranth without the focus.
fn signing_in() -> PluginRun {
    let run = PluginRun::new().packs_to_come(&[SIDE_PACK, FOCUS]);
    let mut run = a_caster_among(run, vec![wand()], None, |table| {
        for (id, scarab) in [(1, LEAD.0), (2087, PLATINUM.0)] {
            let b = table.spells.get_mut(&id).expect("the spell");
            b.raw_comps = [scarab, HERB.0, HERB.0, 0, 0, 0, 0, 0];
            b.comps = vec![scarab, HERB.0];
        }
    });
    run.world_mut()
        .magic
        .school_pack_wcid
        .insert(CREATURE_SCHOOL, FOCI_OF_ENCHANTMENT);
    carry(&mut run, 0x8000_0001, LEAD.1, "Lead Scarab", 3);
    carry(&mut run, 0x8000_0002, PLATINUM.1, "Platinum Scarab", 2);
    run
}

/// The chat's lines on components run out, and the Out of components window's spell.
fn ran_out(run: &mut PluginRun) -> Vec<String> {
    let mut said: Vec<String> = run
        .printed()
        .iter()
        .filter(|l| l.contains("run out of"))
        .cloned()
        .collect();
    let warning = run.host().automation().expect("engine").cast_warning_view();
    said.extend(warning.map(|(spell, _)| format!("window: {spell}")));
    said
}

/// The scarabs came before the focus at sign-in, so Auto-Buff read the formulas used without one
/// and warned of herbs the character never needed.
#[test]
fn nothing_has_run_out_while_the_packs_are_still_arriving_at_sign_in() {
    let mut run = signing_in();
    buff_for(&mut run, 2.0);
    assert_eq!(ran_out(&mut run), Vec::<String>::new(), "no pack is here");
    run.pack_comes(SIDE_PACK, 136, 24, &[0x8000_0003]);
    run.advance(2.0);
    assert_eq!(ran_out(&mut run), Vec::<String>::new(), "no focus or taper");
    carry(&mut run, 0x8000_0003, TAPER.1, "Prismatic Taper", 50);
    run.pack_comes(FOCUS, FOCI_OF_ENCHANTMENT, 0, &[]);
    run.advance(30.0);
    assert_eq!(ran_out(&mut run), Vec::<String>::new());
    assert!(casts(&run, 2087) > 0, "the scarab and tapers are carried");
}

/// With every pack here, a component that really is missing is told of.
#[test]
fn a_component_missing_once_the_packs_are_here_is_told_of() {
    let mut run = signing_in();
    run.pack_comes(SIDE_PACK, 136, 24, &[]);
    run.pack_comes(FOCUS, FOCI_OF_ENCHANTMENT, 0, &[]);
    buff_for(&mut run, 2.0);
    let said = ran_out(&mut run);
    assert!(
        said.iter()
            .any(|l| l.starts_with("You have run out of Prismatic Tapers.")),
        "{said:?}"
    );
    assert!(said.iter().any(|l| l.starts_with("window: ")), "{said:?}");
}
