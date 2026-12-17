//! An item's requirement lines follow the character's skills as they are now, in the examine
//! window and on the hover card: a raised skill, a spell buff, an item's cantrip or vitae that
//! lands or ends recolours the line on the next frame.

use std::collections::BTreeMap;

use pyreal_client_contract::view::DropTarget;
use pyreal_client_model::{NullSink, StatKey, StatType, StatValue, Weenie, World};
use pyreal_client_runtime::hud::{Hud, HudView};
use pyreal_horizon::runtime::watched_appraisals;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_presentation::appraisal::MOD_LOW_FONT;
use pyreal_presentation::equip::CANNOT_ACTIVATE;
use pyreal_primitives::{DataId, LocalTime, ObjectId};
use pyreal_protocol::archive::PackedHash;
use pyreal_protocol::types::appraisal::AppraisalProfile;
use pyreal_protocol::types::qualities::{Enchantment, Skill, StatMod};
use pyreal_rules::enchant::ench_type;

const ME: ObjectId = ObjectId(0x5000_0001);
const WAND: ObjectId = ObjectId(0x8000_0010);
const RING: ObjectId = ObjectId(0x8000_0011);
const ARCANE_LORE: u32 = 14;
const BUFF: u32 = 1234;
const CANTRIP: u32 = 2345;
const VITAE: u32 = 666;
/// The spell category of the Arcane Lore buffs a caster casts.
const ARCANE_LORE_RAISING: u32 = 53;
/// The spell category of the Arcane Lore cantrips on items, apart from the spells.
const EXTRA_ARCANE_LORE_RAISING: u32 = 335;
const LINE: &str = "Activation requires Arcane Lore: 300";

/// A character with Arcane Lore 290 and a wand whose magic asks for 300, assessed.
fn world_and_hud() -> (World, Hud) {
    let mut world = World::new();
    world.player = Some(ME);
    let mut row = Weenie::new(ME);
    let mut q = pyreal_client_model::Qualities::new();
    q.set(
        StatKey::new(StatType::Skill, ARCANE_LORE),
        StatValue::Skill(Skill {
            sac: 2,
            init_level: 290,
            ..Skill::default()
        }),
    );
    row.qualities = Some(q);
    world.tables.weenies.insert(ME, row);
    let mut wand = Weenie::new(WAND);
    wand.pwd.name = "Ivory Wand".into();
    world.tables.weenies.insert(WAND, wand);
    let mut profile = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x6D, 300)],
    });
    world.appraisal.set(WAND, profile);
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.skill_table = Some(pyreal_assets::tables::SkillTable {
        id: DataId(0x0E00_0004),
        buckets: 1,
        skills: [(
            ARCANE_LORE,
            pyreal_assets::tables::SkillBase {
                description: String::new(),
                name: "Arcane Lore".into(),
                icon: 0,
                trained_cost: 0,
                specialized_cost: 0,
                category: 0,
                chargen_use: 0,
                min_level: 1,
                formula: pyreal_assets::tables::SkillFormula {
                    w: 0,
                    x: 0,
                    y: 0,
                    z: 1,
                    attr1: 0,
                    attr2: 0,
                },
                upper_bound: 0.0,
                lower_bound: 0.0,
                learn_mod: 1.0,
            },
        )]
        .into_iter()
        .collect(),
    });
    (world, hud)
}

/// The activation line's colour in the examine window, as the frame builds it.
fn activation_colour(world: &World, hud: &Hud) -> u8 {
    let view = HudView { hud, world };
    let e = pyreal_horizon::state::examined(&view, WAND).expect("examined");
    e.runs
        .iter()
        .find(|(text, _, _)| text.starts_with(LINE))
        .map(|(_, _, c)| *c)
        .expect("the activation line")
}

/// An Arcane Lore enchantment on the character, as `0x02C2` brings it: from a spell (`caster` the
/// one who cast it) or from a worn item's cantrip (`caster` the item).
fn arcane_lore(id: u32, category: u32, caster: ObjectId, value: f32) -> Enchantment {
    Enchantment {
        id,
        category_word: category,
        power_level: 1,
        duration: -1.0,
        caster,
        smod: StatMod {
            kind: ench_type::SKILL | ench_type::ADDITIVE,
            key: ARCANE_LORE,
            value,
        },
        ..Enchantment::default()
    }
}

fn skill_buff(id: u32, value: f32) -> Enchantment {
    arcane_lore(id, ARCANE_LORE_RAISING, ME, value)
}

/// Arcane Lore trained to `init_level + level_from_pp`, as `0x02DD` brings it.
fn raise(world: &mut World, level_from_pp: u16) {
    let key = StatKey::new(StatType::Skill, ARCANE_LORE);
    let skill = StatValue::Skill(Skill {
        sac: 2,
        init_level: 290,
        level_from_pp,
        ..Skill::default()
    });
    assert!(world.apply_stat_update(ME, key, skill, 1, &mut NullSink));
}

/// The wand in the pack with the pointer resting on it, and the runtime's watch of its details.
struct Card {
    h: crate::Harness,
    state: GameState,
    kept: BTreeMap<ObjectId, Appraised>,
}

impl Card {
    fn rest_on_the_wand() -> Self {
        let mut h = crate::Harness::new(Default::default());
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            player_id: Some(ME),
            pack: vec![Item {
                id: WAND,
                name: "Ivory Wand".into(),
                stack: Some(1),
                ..Item::default()
            }],
            ..GameState::default()
        };
        h.ui.windows.open(WindowId::Inventory, -1.0);
        h.frame(&state);
        let at = h
            .ui
            .drops
            .iter()
            .rev()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })) if *container == ME)
            })
            .map(|(r, _)| *r)
            .expect("the first slot is on screen");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        Self {
            h,
            state,
            kept: BTreeMap::new(),
        }
    }

    /// The hover card's activation line colour and its "cannot be activated" note, after the
    /// frames that follow a change, its details read as the runtime reads them each frame.
    fn read(&mut self, world: &World, hud: &Hud) -> (u8, Option<String>) {
        let view = HudView { hud, world };
        self.state.appraised = watched_appraisals(&view, &[WAND], &mut self.kept);
        for _ in 0..30 {
            self.h.frame(&self.state);
        }
        let card = &self.h.ui.windows.item_details()[0];
        let colour = card
            .lines
            .iter()
            .find(|(l, _)| l.starts_with(LINE))
            .map(|(_, c)| *c)
            .expect("the activation line on the card");
        let note = card
            .lines
            .first()
            .filter(|(l, _)| l == CANNOT_ACTIVATE)
            .map(|(l, _)| l.clone());
        (colour, note)
    }
}

fn short() -> (u8, Option<String>) {
    (MOD_LOW_FONT, Some(CANNOT_ACTIVATE.into()))
}

const MET: (u8, Option<String>) = (0, None);

/// 290 is short of 300; a +20 buff meets it; the buff ending makes it short again.
#[test]
fn an_arcane_lore_buff_recolours_the_open_examine_window() {
    let (mut world, hud) = world_and_hud();
    assert_eq!(activation_colour(&world, &hud), MOD_LOW_FONT, "290 of 300");
    assert!(world.update_player_enchantment(&skill_buff(BUFF, 20.0), LocalTime(1.0)));
    assert_eq!(activation_colour(&world, &hud), 0, "310 with the buff");
    assert!(world.remove_player_enchantment(BUFF));
    assert_eq!(activation_colour(&world, &hud), MOD_LOW_FONT, "290 again");
}

/// Vitae lowers the skill the requirement is measured against, and winning it back raises it.
#[test]
fn vitae_counts_against_the_requirement_until_it_is_won_back() {
    let (mut world, hud) = world_and_hud();
    world.update_player_enchantment(&skill_buff(BUFF, 20.0), LocalTime(1.0));
    let vitae = Enchantment {
        id: VITAE,
        duration: -1.0,
        smod: StatMod {
            kind: ench_type::VITAE | ench_type::MULTIPLICATIVE,
            key: 0,
            value: 0.9,
        },
        ..Enchantment::default()
    };
    assert!(world.update_player_enchantment(&vitae, LocalTime(2.0)));
    assert_eq!(
        activation_colour(&world, &hud),
        MOD_LOW_FONT,
        "290 * 0.9 + 20"
    );
    world.remove_player_enchantment(VITAE);
    assert_eq!(
        activation_colour(&world, &hud),
        0,
        "310 once it is won back"
    );
}

/// A raised skill (`PrivateUpdateSkill`) counts at once.
#[test]
fn a_raised_skill_meets_the_requirement_at_once() {
    let (mut world, hud) = world_and_hud();
    assert_eq!(activation_colour(&world, &hud), MOD_LOW_FONT);
    raise(&mut world, 10);
    assert_eq!(activation_colour(&world, &hud), 0, "300 of 300");
}

/// Experience spent on Arcane Lore while the pointer rests on the wand clears its card.
#[test]
fn the_hover_card_follows_a_raised_skill() {
    let (mut world, hud) = world_and_hud();
    let mut card = Card::rest_on_the_wand();
    assert_eq!(card.read(&world, &hud), short(), "290 of 300");
    raise(&mut world, 5);
    assert_eq!(card.read(&world, &hud), short(), "295 of 300");
    raise(&mut world, 10);
    assert_eq!(card.read(&world, &hud), MET, "300 of 300");
}

/// A spell buff landing and running out while the pointer rests on the wand.
#[test]
fn the_hover_card_follows_a_spell_buff() {
    let (mut world, hud) = world_and_hud();
    let mut card = Card::rest_on_the_wand();
    assert_eq!(card.read(&world, &hud), short(), "290 of 300");
    assert!(world.update_player_enchantment(&skill_buff(BUFF, 35.0), LocalTime(1.0)));
    assert_eq!(card.read(&world, &hud), MET, "325 with the spell");
    assert!(world.remove_player_enchantment(BUFF));
    assert_eq!(card.read(&world, &hud), short(), "290 when it ends");
}

/// A worn ring's cantrip is cast on the wearer, so it counts like a spell, and stacks with one
/// because its category is its own. Taking the ring off removes it.
#[test]
fn the_hover_card_follows_an_items_cantrip() {
    let (mut world, hud) = world_and_hud();
    let mut card = Card::rest_on_the_wand();
    assert!(world.update_player_enchantment(&skill_buff(BUFF, 5.0), LocalTime(1.0)));
    assert_eq!(card.read(&world, &hud), short(), "295 with the spell");
    let cantrip = arcane_lore(CANTRIP, EXTRA_ARCANE_LORE_RAISING, RING, 5.0);
    assert!(world.update_player_enchantment(&cantrip, LocalTime(2.0)));
    assert_eq!(card.read(&world, &hud), MET, "300 with the ring on");
    assert!(world.remove_player_enchantment(CANTRIP));
    assert_eq!(card.read(&world, &hud), short(), "295 with the ring off");
    assert!(world.update_player_enchantment(&cantrip, LocalTime(3.0)));
    assert!(world.remove_player_enchantment(BUFF));
    assert_eq!(card.read(&world, &hud), short(), "295 when the spell ends");
}
