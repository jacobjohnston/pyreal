//! A spell bar slot says in its tooltip why its spell cannot be cast, and the setting keeps every
//! slot lit.

use pyreal_client_contract::spellbook::SpellUnready;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Spell};

use crate::Harness;

fn spell(id: u32, name: &str) -> Spell {
    Spell {
        charge: None,
        id,
        name: name.into(),
        school: 1,
        level: 1,
        ac_icon: 0,
        icon_power: 0,
        bitfield: 0,
        topic: None,
    }
}

/// Three spells on the bar: one lacking a component, one whose target is too far, one ready.
fn bar() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        spells: vec![
            spell(7, "Flame Bolt I"),
            spell(8, "Frost Bolt I"),
            spell(9, "Strength Self I"),
        ],
        spell_tabs: vec![vec![7, 8, 9]],
        spell_unready: [
            (
                7,
                SpellUnready::MissingComponent(Some("Lead Scarab".into())),
            ),
            (8, SpellUnready::OutOfRange),
        ]
        .into_iter()
        .collect(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    }
}

/// The tooltip's lines over spell bar slot `i`.
fn tip_over(h: &mut Harness, state: &GameState, i: usize) -> Vec<String> {
    use pyreal_horizon::ui::kit::Drop;
    h.frame(state);
    let r =
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
            .map(|(r, _)| *r)
            .expect("the spell slot is on screen");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.ui.hud
        .shown_tip()
        .map(|(_, lines)| lines.to_vec())
        .unwrap_or_default()
}

#[test]
fn a_spell_slot_s_tooltip_says_why_it_is_dimmed() {
    let state = bar();
    let mut h = Harness::new(HorizonOptions::default());
    assert_eq!(
        tip_over(&mut h, &state, 0),
        [
            "Spell",
            "A required spell component is missing: Lead Scarab."
        ]
    );
    assert_eq!(
        tip_over(&mut h, &state, 1),
        ["Spell", "Your target is out of range."]
    );
    assert_eq!(tip_over(&mut h, &state, 2), ["Spell"]);
}

#[test]
fn with_dimming_off_a_spell_slot_says_nothing_of_why() {
    let state = bar();
    let mut h = Harness::new(HorizonOptions {
        spell_dimming: false,
        ..HorizonOptions::default()
    });
    // The setting is taken at the foot of the first frame.
    h.frame(&state);
    assert_eq!(tip_over(&mut h, &state, 0), ["Spell"]);
    assert_eq!(tip_over(&mut h, &state, 1), ["Spell"]);
}

#[test]
fn the_two_reasons_tint_a_slot_differently() {
    use pyreal_horizon::ui::hud::{unready_tint, LACKING_TINT, OUT_OF_RANGE_TINT};
    assert_eq!(
        unready_tint(&SpellUnready::MissingComponent(None)),
        LACKING_TINT
    );
    assert_eq!(unready_tint(&SpellUnready::OutOfRange), OUT_OF_RANGE_TINT);
    assert_ne!(LACKING_TINT, OUT_OF_RANGE_TINT);
    // Out of range keeps the spell's colours at a fifth of their opacity.
    assert_eq!(OUT_OF_RANGE_TINT & 0x00FF_FFFF, 0x00FF_FFFF);
    assert_eq!(OUT_OF_RANGE_TINT >> 24, 255 / 5);
    // A missing component darkens the spell at full opacity, red a little above green and blue.
    let [a, r, g, b] = LACKING_TINT.to_be_bytes();
    assert_eq!(a, 255);
    assert_eq!(g, b);
    assert!(r > g && r < 128 && r - g <= 64, "{LACKING_TINT:08X}");
}

/// A spell's tooltip says a missing component in red and a target out of range in yellow, and
/// its other lines keep the tooltip's own colour.
#[test]
fn a_spell_slot_s_tooltip_colours_why_it_is_dimmed() {
    use pyreal_horizon::ui::hud::{LACKING_TEXT, OUT_OF_RANGE_TEXT};
    let state = bar();
    let mut h = Harness::new(HorizonOptions::default());
    tip_over(&mut h, &state, 0);
    assert_eq!(h.ui.hud.shown_tip_colours(), [0, LACKING_TEXT]);
    tip_over(&mut h, &state, 1);
    assert_eq!(h.ui.hud.shown_tip_colours(), [0, OUT_OF_RANGE_TEXT]);
    tip_over(&mut h, &state, 2);
    assert!(h.ui.hud.shown_tip_colours().is_empty());
    // Red leads in the one, red and green together in the other.
    let [_, r, g, b] = LACKING_TEXT.to_be_bytes();
    assert!(r > 200 && g < 128 && b < 128);
    let [_, r, g, b] = OUT_OF_RANGE_TEXT.to_be_bytes();
    assert!(r > 200 && g > 200 && b < 128);
}

/// A spell of a school the character has not trained says so in red, after any reason it is
/// dimmed. A specialized school counts as trained, and nothing is said before the skills come.
#[test]
fn a_spell_slot_names_an_untrained_school_in_red() {
    use pyreal_horizon::ui::game::Skill;
    use pyreal_horizon::ui::hud::{LACKING_TEXT, UNTRAINED_TEXT};
    let skill = |id, training| Skill {
        id,
        training,
        ..Skill::default()
    };
    let mut state = bar();
    // Strength Self I is Creature Enchantment; War Magic is trained.
    state.spells[2].school = 4;
    state.skills = vec![skill(34, 2), skill(31, 1)];
    let mut h = Harness::new(HorizonOptions::default());
    assert_eq!(
        tip_over(&mut h, &state, 2),
        ["Spell", "You are not trained in Creature Enchantment."]
    );
    assert_eq!(h.ui.hud.shown_tip_colours(), [0, UNTRAINED_TEXT]);
    assert_eq!(
        tip_over(&mut h, &state, 0),
        [
            "Spell",
            "A required spell component is missing: Lead Scarab."
        ],
        "a trained school"
    );
    // A Life spell with no Life Magic among the skills, lacking a component too.
    state.spells[0].school = 2;
    assert_eq!(
        tip_over(&mut h, &state, 0),
        [
            "Spell",
            "A required spell component is missing: Lead Scarab.",
            "You are not trained in Life Magic."
        ]
    );
    assert_eq!(
        h.ui.hud.shown_tip_colours(),
        [0, LACKING_TEXT, UNTRAINED_TEXT]
    );
    state.skills[1].training = 3;
    assert_eq!(tip_over(&mut h, &state, 2), ["Spell"], "specialized");
    state.skills.clear();
    assert_eq!(
        tip_over(&mut h, &state, 2),
        ["Spell"],
        "before the skills are known"
    );
}

/// A recall on the spell bar or the shortcut bar says where it leads once the client knows, and
/// nothing of it before.
#[test]
fn a_recall_s_tooltip_says_where_it_leads_when_known() {
    use pyreal_client_runtime::travel::{SpellPlace, SpellPlaces};
    use pyreal_horizon::ui::game::Shortcut;
    let to = pyreal_primitives::Position::new(
        pyreal_primitives::CellId(0x01F5_0229),
        pyreal_primitives::Frame::default(),
    );
    let place = |ties| SpellPlace {
        ties,
        place: pyreal_navigation::RecallPlace {
            to: Some(to),
            name: Some("Marketplace".into()),
            portal: None,
        },
    };
    let mut state = bar();
    state.spells = vec![
        spell(1635, "Lifestone Recall"),
        spell(2644, "Lifestone Tie"),
        spell(48, "Primary Portal Recall"),
    ];
    state.spell_tabs = vec![vec![1635, 2644, 48]];
    state.spell_unready = [(1635, SpellUnready::OutOfRange)].into_iter().collect();
    state.shortcuts = vec![Shortcut {
        index: 0,
        name: "Lifestone Recall".into(),
        object: None,
        spell: Some(1635),
        ac_icon: None,
        cooldown: None,
        look: None,
    }];
    let mut h = Harness::new(HorizonOptions::default());
    assert_eq!(tip_over(&mut h, &state, 1), ["Spell"], "nothing is known");
    state.spell_places = std::sync::Arc::new(SpellPlaces::from([
        (1635, place(false)),
        (2644, place(true)),
    ]));
    assert_eq!(
        tip_over(&mut h, &state, 0),
        [
            "Spell",
            "Destination: Marketplace",
            "Your target is out of range."
        ]
    );
    assert_eq!(
        h.ui.hud.shown_tip_colours(),
        [0, 0, pyreal_horizon::ui::hud::OUT_OF_RANGE_TEXT]
    );
    assert_eq!(
        tip_over(&mut h, &state, 1),
        ["Spell", "Tied to: Marketplace"]
    );
    assert_eq!(tip_over(&mut h, &state, 2), ["Spell"], "one not known");
    let (r, _) = h.ui.hud.drop_slots[0];
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    let (_, lines) = h.ui.hud.shown_tip().expect("the shortcut's tooltip");
    assert_eq!(lines, ["Shortcut", "Destination: Marketplace"]);
}
