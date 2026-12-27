//! The Monsters window, RynthAi's Monsters panel: it opens from the RynthAi window, lists the
//! DEFAULT row and the monsters met, in sight or named by a rule, takes typed numbers, changes
//! rules as RynthAi does, asks nothing for what Pyreal has nothing behind, and follows the text
//! rules. An instrument draws it into PNG files for a person to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{Blip, BlipKind, GameState};
use pyreal_horizon::ui::input::{vk, InputFrame};
use pyreal_horizon::ui::monsters::Monster;
use pyreal_horizon::ui::panels::automation::{
    CombatPage, CombatRequest, PetsAsk, RuleView, WeaponPick,
};
use pyreal_horizon::ui::panels::monster_rules::{
    model, FightView, HealthFrom, MonsterFact, MonsterFacts, Page, PetsView, Who,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

fn rule(name: &str, part: bool, priority: i32) -> RuleView {
    RuleView {
        name: name.into(),
        part,
        priority,
        ..RuleView::default()
    }
}

/// A rule for one monster, one for a part of a name, and the DEFAULT row.
fn rules() -> Vec<RuleView> {
    vec![
        rule("Drudge Skulker", false, 5),
        rule("Olthoi", true, 3),
        rule("", false, 1),
    ]
}

fn page(selected: Option<(u32, &str)>) -> CombatPage {
    CombatPage {
        rules: rules(),
        weapons: vec!["Fire Axe".into(), "Ivory Wand".into()],
        selected: selected.map(|(id, n)| (id, n.to_owned())),
        ..CombatPage::default()
    }
}

fn blip(id: u32, name: &str) -> Blip {
    Blip {
        id: ObjectId(id),
        dx: 3.0,
        dy: 4.0,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: name.into(),
    }
}

/// A world with a Mosswart in sight.
fn world() -> GameState {
    GameState {
        blips: vec![blip(7, "Mosswart")],
        ..in_world()
    }
}

fn harness_and_art(scheme: ColourScheme) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    (h, art)
}

/// A Tusker the character has killed three times.
fn tusker() -> Monster {
    Monster {
        name: "Tusker".into(),
        kills: 3,
        paid_kills: 3,
        kill_xp: 3000,
        timed_kills: 3,
        kill_seconds: 12.0,
        your_blows: 40,
        it_evaded: 4,
        ..Monster::default()
    }
}

/// The window open over `page`, a Tusker in the Journal's record.
fn opened_with(state: &GameState, page: CombatPage) -> (Harness, Arc<Art>) {
    let (mut h, art) = harness_and_art(ColourScheme::Horizon);
    h.frame(state);
    h.ui.windows.automation.view.combat = page;
    h.ui.windows
        .monsters
        .by_name
        .insert("tusker".into(), tusker());
    h.ui.windows.open_by_name("monsters");
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_combat_requests();
    (h, art)
}

fn opened(state: &GameState) -> Harness {
    opened_with(state, page(None)).0
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .monster_rules
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn control(h: &Harness, name: &str) -> Rect {
    find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .monster_rules
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    })
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = control(h, name);
    click_rect(h, state, r);
}

fn asked(h: &mut Harness) -> Vec<CombatRequest> {
    h.ui.windows.automation.take_combat_requests()
}

/// Clicks the box `name`, types `words` and presses `key`.
fn type_into(h: &mut Harness, state: &GameState, name: &str, words: &str, key: usize) {
    click(h, state, name);
    h.input.chars = words.chars().collect();
    h.frame(state);
    h.input.keys.push(key);
    h.frame(state);
    h.frame(state);
}

fn stored(h: &Harness, name: &str) -> RuleView {
    h.ui.windows
        .automation
        .view
        .combat
        .rules
        .iter()
        .find(|r| r.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("no rule {name:?}"))
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.monster_rules.texts.iter().any(|t| t == text)
}

/// The one change asked for: where and what.
fn one_rule(h: &mut Harness) -> (Option<usize>, RuleView) {
    let mut all = asked(h);
    assert_eq!(all.len(), 1, "{all:?}");
    match all.remove(0) {
        CombatRequest::SetRule { at, rule } => (at, *rule),
        other => panic!("not a rule: {other:?}"),
    }
}

#[test]
fn the_rynthai_windows_monsters_control_opens_it() {
    let state = in_world();
    let (mut h, _) = harness_and_art(ColourScheme::Horizon);
    h.frame(&state);
    h.ui.windows.open_by_name("rynthai");
    for _ in 0..30 {
        h.frame(&state);
    }
    let launcher =
        h.ui.windows
            .rynthai
            .state
            .controls
            .iter()
            .find(|(n, _)| n == "launcher Monsters")
            .map(|(_, r)| *r)
            .expect("the Monsters launcher");
    click_rect(&mut h, &state, launcher);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
}

#[test]
fn the_table_lists_the_default_row_and_the_monsters_met_in_sight_or_with_a_rule() {
    let state = world();
    let h = opened(&state);
    for c in [
        "default",
        "monster Drudge Skulker",
        "monster Mosswart",
        "monster Tusker",
        "weapon filter",
        "search",
        "nearby first",
        "prefer",
        "add selected",
        "reset stats",
        "name rules",
        "priority DEFAULT",
        "weapon DEFAULT",
        "off hand DEFAULT",
        "pet DEFAULT",
        "prefer DEFAULT",
        "debuffs DEFAULT",
        "follow Mosswart",
        "remove Tusker",
    ] {
        control(&h, c);
    }
    // A part of a name is a name rule, and no monster.
    assert!(find(&h, "monster Olthoi").is_none());
    for t in ["DEFAULT", "Name rules (2)", "Tusker", "4.0"] {
        assert!(shows(&h, t), "{t:?} is not drawn");
    }
    // Every control is big enough to hit.
    for (name, r) in &h.ui.windows.monster_rules.controls {
        assert!(r.h >= 20.0 && r.w >= 20.0, "{name} is {}x{}", r.w, r.h);
    }
}

#[test]
fn a_priority_is_typed_into_its_box() {
    let state = world();
    let mut h = opened(&state);
    type_into(&mut h, &state, "priority Drudge Skulker", "250", vk::ENTER);
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.priority), (Some(0), 250));
    assert!(shows(&h, "250"));

    // A monster without a rule gets one of its own, before the DEFAULT row.
    type_into(&mut h, &state, "priority Mosswart", "7", vk::ENTER);
    let (at, r) = one_rule(&mut h);
    assert_eq!(at, None);
    assert_eq!(
        (r.name.as_str(), r.part, r.priority),
        ("Mosswart", false, 7)
    );
    assert_eq!(r.weapon, WeaponPick::Default);
    let names: Vec<String> =
        h.ui.windows
            .automation
            .view
            .combat
            .rules
            .iter()
            .map(|r| r.name.clone())
            .collect();
    assert_eq!(names, ["Drudge Skulker", "Olthoi", "Mosswart", ""]);

    // RynthAi's 0 never attacks; the most is 999.
    type_into(&mut h, &state, "priority Mosswart", "0", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.priority, -1);
    type_into(&mut h, &state, "priority Mosswart", "5000", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.priority, model::TOP_PRIORITY);
    // What is no number changes nothing.
    type_into(&mut h, &state, "priority Mosswart", "lots", vk::ENTER);
    assert!(asked(&mut h).is_empty());
}

#[test]
fn a_press_elsewhere_enters_a_box_and_escape_leaves_it() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "priority Drudge Skulker");
    h.input.chars = "33".chars().collect();
    h.frame(&state);
    assert!(h.ui.windows.monster_rules.typing());
    assert!(asked(&mut h).is_empty(), "not yet entered");
    click(&mut h, &state, "nearby first");
    assert_eq!(one_rule(&mut h).1.priority, 33);

    type_into(&mut h, &state, "priority Drudge Skulker", "44", vk::ESCAPE);
    assert!(asked(&mut h).is_empty());
    assert_eq!(stored(&h, "Drudge Skulker").priority, 33);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
    assert!(!h.ui.windows.monster_rules.typing());
}

#[test]
fn minus_and_plus_step_the_priority() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "priority up Drudge Skulker");
    assert_eq!(one_rule(&mut h).1.priority, 6);
    // Down from 1 is never attacked.
    click(&mut h, &state, "priority down DEFAULT");
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.priority), (Some(2), -1));
}

#[test]
fn the_d_switch_gives_a_monster_its_own_rule_and_takes_it_back() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "follow Mosswart");
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.name.as_str(), r.part), (None, "Mosswart", false));
    click(&mut h, &state, "follow Mosswart");
    assert_eq!(asked(&mut h), [CombatRequest::RemoveRule(2)]);
    assert_eq!(h.ui.windows.automation.view.combat.rules, rules());
}

#[test]
fn debuffs_are_switched_in_their_popup_in_the_order_they_are_cast() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "debuffs Drudge Skulker");
    click(&mut h, &state, "debuff Vuln");
    assert_eq!(one_rule(&mut h).1.debuffs, ["vulnerability"]);
    click(&mut h, &state, "debuff Imperil");
    assert_eq!(one_rule(&mut h).1.debuffs, ["imperil", "vulnerability"]);
    click(&mut h, &state, "debuff Corrosion");
    assert_eq!(
        one_rule(&mut h).1.debuffs,
        ["imperil", "vulnerability", "corrosion"]
    );
    assert!(shows(&h, "IVC"));

    // A press beside the popup closes it and presses nothing else.
    click(&mut h, &state, "priority up DEFAULT");
    assert!(asked(&mut h).is_empty());
    assert!(find(&h, "debuffs done").is_none());
    click(&mut h, &state, "priority up DEFAULT");
    assert_eq!(one_rule(&mut h).1.priority, 2);

    click(&mut h, &state, "debuffs Drudge Skulker");
    click(&mut h, &state, "debuffs done");
    assert!(find(&h, "debuffs done").is_none());
    assert!(asked(&mut h).is_empty());
}

#[test]
fn the_default_rows_weapon_is_picked_from_a_list_and_others_show_it() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "weapon DEFAULT");
    click(&mut h, &state, "item Ivory Wand");
    let (at, r) = one_rule(&mut h);
    assert_eq!(at, Some(2));
    assert_eq!(r.weapon, WeaponPick::Named("Ivory Wand".into()));
    // The monsters that leave their weapon at Default show the DEFAULT row's.
    let wands =
        h.ui.windows
            .monster_rules
            .texts
            .iter()
            .filter(|t| t.as_str() == "Ivory Wand")
            .count();
    assert!(wands >= 3, "{wands}");
}

#[test]
fn name_rules_are_added_and_deleted_after_a_second_press() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "name rules");
    control(&h, "rule Olthoi");
    type_into(&mut h, &state, "new name part", "Tumerok", vk::ENTER);
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.name.as_str(), r.part), (None, "Tumerok", true));
    assert_eq!(r.priority, 1, "a copy of the DEFAULT row");
    click(&mut h, &state, "delete rule Tumerok");
    assert!(asked(&mut h).is_empty(), "asked twice");
    click(&mut h, &state, "delete rule Tumerok");
    assert_eq!(asked(&mut h), [CombatRequest::RemoveRule(3)]);
    assert_eq!(h.ui.windows.automation.view.combat.rules, rules());
}

#[test]
fn removing_a_monster_asks_first_and_forgets_it() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "remove Tusker");
    click(&mut h, &state, "cancel remove");
    assert!(h.ui.windows.monsters.by_name.contains_key("tusker"));
    click(&mut h, &state, "remove Tusker");
    click(&mut h, &state, "confirm remove");
    assert!(!h.ui.windows.monsters.by_name.contains_key("tusker"));
    assert!(find(&h, "monster Tusker").is_none());
    assert!(asked(&mut h).is_empty(), "it had no rule");

    click(&mut h, &state, "remove Drudge Skulker");
    click(&mut h, &state, "confirm remove");
    assert_eq!(asked(&mut h), [CombatRequest::RemoveRule(0)]);
}

#[test]
fn add_selected_gives_the_selected_monster_a_rule_and_opens_it() {
    let state = world();
    let (mut h, _) = opened_with(&state, page(Some((7, "Mosswart"))));
    click(&mut h, &state, "add selected");
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.name.as_str()), (None, "Mosswart"));
    assert_eq!(
        h.ui.windows.monster_rules.page,
        Page::Detail(Who::Monster("Mosswart".into()))
    );
    click(&mut h, &state, "test");
    assert_eq!(asked(&mut h), [CombatRequest::Test(7)]);
}

#[test]
fn the_detail_page_takes_a_typed_power_and_shapes_and_goes_back() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "monster Drudge Skulker");
    assert!(matches!(
        h.ui.windows.monster_rules.page,
        Page::Detail(Who::Monster(_))
    ));
    type_into(&mut h, &state, "power percent", "65", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.power, "65");
    type_into(&mut h, &state, "power percent", "400", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.power, "100");
    click(&mut h, &state, "shape Arc");
    assert_eq!(one_rule(&mut h).1.shapes, ["arc"]);
    click(&mut h, &state, "attack");
    assert!(!one_rule(&mut h).1.attack);
    type_into(&mut h, &state, "priority Drudge Skulker", "12", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.priority, 12);
    click(&mut h, &state, "Damage");
    click(&mut h, &state, "item Fire");
    assert_eq!(one_rule(&mut h).1.damage.as_deref(), Some("fire"));
    click(&mut h, &state, "Height");
    click(&mut h, &state, "item Low");
    assert_eq!(one_rule(&mut h).1.height.as_deref(), Some("low"));
    click(&mut h, &state, "back");
    assert_eq!(h.ui.windows.monster_rules.page, Page::List);

    // Escape leaves the page before it closes the window.
    click(&mut h, &state, "default");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_rules.page, Page::List);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
}

/// Escape pressed for a frame, and the frame after it.
fn escape(h: &mut Harness, state: &GameState) {
    h.input.keys.push(vk::ESCAPE);
    h.frame(state);
    h.frame(state);
}

#[test]
fn escape_leaves_the_detail_page_only_while_monsters_is_the_window_on_top() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "monster Drudge Skulker");
    let detail = |h: &Harness| matches!(h.ui.windows.monster_rules.page, Page::Detail(_));
    assert!(detail(&h));
    // A window opened over it closes first, and the page stays.
    h.ui.windows.open(WindowId::Character, h.ui.time - 1.0);
    h.frame(&state);
    escape(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::Character));
    assert!(detail(&h), "the page stayed");
    // On top again, Escape leaves the page, then closes the window.
    escape(&mut h, &state);
    assert_eq!(h.ui.windows.monster_rules.page, Page::List);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
    escape(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::Monsters));
}

#[test]
fn a_name_rule_is_renamed_and_deleted_from_its_page() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "name rules");
    click(&mut h, &state, "edit rule Olthoi");
    type_into(&mut h, &state, "rule name", "Olthoi Soldier", vk::ENTER);
    let (at, r) = one_rule(&mut h);
    assert_eq!(
        (at, r.name.as_str(), r.part),
        (Some(1), "Olthoi Soldier", true)
    );
    click(&mut h, &state, "Delete rule");
    click(&mut h, &state, "confirm yes");
    assert_eq!(asked(&mut h), [CombatRequest::RemoveRule(1)]);
    assert_eq!(h.ui.windows.monster_rules.page, Page::List);
}

#[test]
fn what_pyreal_has_nothing_behind_asks_for_nothing() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "name rules");
    // Nothing is selected to add.
    for c in ["add selected", "target"] {
        click(&mut h, &state, c);
    }
    assert!(find(&h, "tier").is_none(), "no difficulty tier key");
    // The game has no Nether vulnerability to cast, so Extra vuln offers none.
    click(&mut h, &state, "monster Drudge Skulker");
    click(&mut h, &state, "Extra vuln");
    assert!(find(&h, "item Nether").is_none(), "no Nether vulnerability");
    assert!(find(&h, "item Acid").is_some());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    // A monster's own rule is matched by its name: it has no expression box.
    assert!(find(&h, "Match expression").is_none());
    assert!(find(&h, "match expression").is_none());
    click(&mut h, &state, "test");
    assert!(asked(&mut h).is_empty());
    assert_eq!(h.ui.windows.automation.view.combat.rules, rules());
}

#[test]
fn a_rules_pet_and_kite_are_picked_from_lists() {
    let state = world();
    let mut h = opened(&state);
    // In the table: Mosswart gets its own rule with a cold pet.
    click(&mut h, &state, "pet Mosswart");
    click(&mut h, &state, "item Cold");
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.name.as_str()), (None, "Mosswart"));
    assert_eq!(r.pet_damage.as_deref(), Some("cold"));
    // On a page: pull the Drudge away, then leave it to the DEFAULT row again.
    click(&mut h, &state, "monster Drudge Skulker");
    click(&mut h, &state, "Kite");
    click(&mut h, &state, "item Pull away");
    assert_eq!(one_rule(&mut h).1.kite, Some(true));
    assert!(shows(&h, "Pull away"));
    click(&mut h, &state, "Kite");
    click(&mut h, &state, "item Default");
    assert_eq!(one_rule(&mut h).1.kite, None);
    click(&mut h, &state, "Pet");
    click(&mut h, &state, "item Fire");
    assert_eq!(one_rule(&mut h).1.pet_damage.as_deref(), Some("fire"));
    // The DEFAULT row's kite is Off or Pull away; what others leave unsaid follows it.
    click(&mut h, &state, "back");
    click(&mut h, &state, "default");
    click(&mut h, &state, "Kite");
    click(&mut h, &state, "item Pull away");
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.kite), (Some(3), Some(true)));
    assert_eq!(
        model::fought(&h.ui.windows.automation.view.combat.rules, "Tusker").kite,
        Some(true)
    );
}

#[test]
fn a_match_expression_is_typed_into_a_name_rule_and_makes_a_rule_of_its_own() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "name rules");
    type_into(
        &mut h,
        &state,
        "expression Olthoi",
        "maxhp > 500",
        vk::ENTER,
    );
    let (at, r) = one_rule(&mut h);
    assert_eq!((at, r.expression.as_str()), (Some(1), "maxhp > 500"));
    // The panel can't weigh it, so it decides nothing here: the engine does.
    assert_eq!(
        model::deciding(&h.ui.windows.automation.view.combat.rules, "Olthoi Soldier"),
        Some(2)
    );
    // A rule by its expression alone.
    type_into(&mut h, &state, "new expression", "species == 47", vk::ENTER);
    let (at, r) = one_rule(&mut h);
    assert_eq!(
        (at, r.name.as_str(), r.expression.as_str(), r.part),
        (None, "", "species == 47", true)
    );
    assert!(!model::is_default(&r));
    assert!(shows(&h, "(by expression)"));
    // Emptied, a rule with no name keeps its expression; a name rule matches by name again.
    type_into(&mut h, &state, "expression #3", "by name only", vk::ENTER);
    assert!(asked(&mut h).is_empty());
    type_into(
        &mut h,
        &state,
        "expression Olthoi",
        "by name only",
        vk::ENTER,
    );
    let (_, r) = one_rule(&mut h);
    assert!(r.expression.is_empty());
    // Its own page takes it too.
    click(&mut h, &state, "edit rule Olthoi");
    type_into(&mut h, &state, "match expression", "range < 10", vk::ENTER);
    assert_eq!(one_rule(&mut h).1.expression, "range < 10");
}

#[test]
fn your_own_debuffs_are_typed_comma_separated() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "debuffs DEFAULT");
    type_into(
        &mut h,
        &state,
        "your own debuffs",
        "Clumsiness Other, Bafflement Other VI, clumsiness other",
        vk::ENTER,
    );
    let (at, r) = one_rule(&mut h);
    assert_eq!(at, Some(2));
    assert_eq!(
        r.custom_debuffs,
        ["Clumsiness Other", "Bafflement Other VI"]
    );
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, "monster Drudge Skulker");
    type_into(
        &mut h,
        &state,
        "Your own debuffs",
        "Corrosion Vulnerability Other",
        vk::ENTER,
    );
    assert_eq!(
        one_rule(&mut h).1.custom_debuffs,
        ["Corrosion Vulnerability Other"]
    );
    type_into(&mut h, &state, "Your own debuffs", "none", vk::ENTER);
    assert!(one_rule(&mut h).1.custom_debuffs.is_empty());
}

#[test]
fn an_off_hand_can_name_a_shield_carried() {
    let state = world();
    let mut h = opened(&state);
    // With none carried there is nothing to name.
    click(&mut h, &state, "off hand DEFAULT");
    click(&mut h, &state, "item A particular item");
    assert!(asked(&mut h).is_empty());
    h.input.keys.push(vk::ESCAPE);
    h.frame(&state);
    h.frame(&state);
    h.ui.windows.monster_rules.set_facts(facts());
    h.frame(&state);
    click(&mut h, &state, "off hand Drudge Skulker");
    click(&mut h, &state, "item Hold: Kite Shield");
    let r = one_rule(&mut h).1;
    assert_eq!(
        (r.off_hand_item.as_deref(), r.off_hand.as_deref()),
        (Some("Kite Shield"), None)
    );
    assert!(shows(&h, "Kite Shield"));
    // A kind of off hand lets the item go.
    click(&mut h, &state, "off hand Drudge Skulker");
    click(&mut h, &state, "item Shield");
    let r = one_rule(&mut h).1;
    assert_eq!(
        (r.off_hand_item, r.off_hand.as_deref()),
        (None, Some("shield"))
    );
}

#[test]
fn the_default_page_sets_summons_and_the_pull_with_typed_numbers() {
    let state = world();
    let mut h = opened(&state);
    h.ui.windows.monster_rules.set_facts(facts());
    h.frame(&state);
    click(&mut h, &state, "default");
    assert!(shows(&h, "Carried: Fire K'nath Essence (50)"));
    click(&mut h, &state, "summon pets");
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Summon(true))]);
    // Its box is ticked at once: pressed again, it turns summoning off, and once more on.
    click(&mut h, &state, "summon pets");
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Summon(false))]);
    click(&mut h, &state, "summon pets");
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Summon(true))]);
    type_into(&mut h, &state, "pet range", "8", vk::ENTER);
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Range(8))]);
    type_into(&mut h, &state, "monsters", "500", vk::ENTER);
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Monsters(20))]);
    click(&mut h, &state, "monsters down");
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Monsters(19))]);
    // Pet Range goes no farther than 50 metres, as RynthAi keeps it.
    type_into(&mut h, &state, "pet range", "80", vk::ENTER);
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Range(50))]);
    click(&mut h, &state, "refill essences");
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::Refill(false))]);
    click(&mut h, &state, "pet element");
    click(&mut h, &state, "item Acid");
    assert_eq!(
        asked(&mut h),
        [CombatRequest::Pets(PetsAsk::Element(Some("acid".into())))]
    );
    // The pull goes no nearer than 3 metres.
    type_into(&mut h, &state, "pull", "1", vk::ENTER);
    assert_eq!(asked(&mut h), [CombatRequest::Pets(PetsAsk::KiteMetres(3))]);
    click(&mut h, &state, "tag first");
    assert_eq!(
        asked(&mut h),
        [CombatRequest::Pets(PetsAsk::KiteTagFirst(false))]
    );
    // A monster's page says what summoning does for it.
    click(&mut h, &state, "back");
    click(&mut h, &state, "monster Tusker");
    assert!(
        shows(&h, "A pet of Acid when 19 monsters are within 50 meters."),
        "{:?}",
        h.ui.windows.monster_rules.texts
    );
    // The boxes are big enough to type into.
    click(&mut h, &state, "back");
    click(&mut h, &state, "default");
    for c in ["pet range", "monsters", "pull"] {
        let r = control(&h, c);
        assert!(r.w >= 50.0 && r.h >= 20.0, "{c} is {}x{}", r.w, r.h);
    }
}

#[test]
fn reset_stats_asks_first_and_keeps_the_monsters() {
    let state = world();
    let mut h = opened(&state);
    click(&mut h, &state, "reset stats");
    click(&mut h, &state, "cancel reset");
    assert_eq!(h.ui.windows.monsters.by_name["tusker"].kills, 3);
    click(&mut h, &state, "reset stats");
    click(&mut h, &state, "confirm reset");
    let t = &h.ui.windows.monsters.by_name["tusker"];
    assert_eq!((t.kills, t.kill_xp, t.your_blows), (0, 0, 0));
    assert!(asked(&mut h).is_empty());
}

fn facts() -> MonsterFacts {
    MonsterFacts {
        fight: FightView {
            weapon: Some("Fire Axe".into()),
            off_hand: "Shield".into(),
            height: "High".into(),
            power: "85 percent".into(),
        },
        monsters: vec![
            MonsterFact {
                name: "Drudge Skulker".into(),
                health: Some((120, HealthFrom::Appraised)),
                shares: vec![
                    ("slash".into(), 1.0),
                    ("fire".into(), 1.4),
                    ("cold".into(), 0.5),
                ],
                weak: vec!["fire".into()],
                says: "From the weakness table.".into(),
            },
            MonsterFact {
                name: "Tusker".into(),
                health: Some((900, HealthFrom::Kills)),
                shares: vec![("bludgeon".into(), 1.2)],
                weak: vec!["bludgeon".into()],
                says: "From the weakness table.".into(),
            },
        ],
        pets: PetsView {
            essences: vec!["Fire K'nath Essence (50)".into()],
            ..PetsView::default()
        },
        off_hands: vec!["Kite Shield".into()],
    }
}

#[test]
fn it_asks_what_the_client_knows_of_the_monsters_shown_and_shows_it() {
    let state = world();
    let mut h = opened(&state);
    let wanted =
        h.ui.windows
            .monster_rules
            .facts_wanted()
            .expect("what is shown");
    assert_eq!(wanted, ["Drudge Skulker", "Mosswart", "Tusker"]);
    assert_eq!(h.ui.windows.monster_rules.facts_wanted(), None);
    h.ui.windows.monster_rules.set_facts(facts());
    h.frame(&state);
    for t in ["120", "900", "Fire", "Bludgeon", "As set: Fire Axe"] {
        assert!(shows(&h, t), "{t:?} is not drawn");
    }
    // Again after a second.
    for _ in 0..70 {
        h.frame(&state);
    }
    assert!(h.ui.windows.monster_rules.facts_wanted().is_some());
}

#[test]
fn with_no_character_it_says_so() {
    let state = in_world();
    let (h, _) = opened_with(&state, CombatPage::default());
    assert!(shows(&h, "No character in the world."));
}

#[test]
fn every_line_it_shows_follows_the_text_rules() {
    let state = world();
    let (mut h, _) = opened_with(&state, page(Some((7, "Mosswart"))));
    h.ui.windows.monster_rules.set_facts(facts());
    let mut all: Vec<String> = Vec::new();
    let mut gather = |h: &mut Harness| {
        h.frame(&state);
        all.extend(h.ui.windows.monster_rules.texts.iter().cloned());
    };
    gather(&mut h);
    click(&mut h, &state, "name rules");
    gather(&mut h);
    for list in [
        "weapon filter",
        "prefer",
        "weapon DEFAULT",
        "off hand DEFAULT",
        "debuffs Mosswart",
        "remove Tusker",
    ] {
        click(&mut h, &state, list);
        gather(&mut h);
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
        h.frame(&state);
    }
    for open in [
        "default",
        "rule Olthoi",
        "monster Drudge Skulker",
        "monster Tusker",
        "monster Mosswart",
    ] {
        click(&mut h, &state, open);
        gather(&mut h);
        click(&mut h, &state, "Power");
        gather(&mut h);
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
        h.frame(&state);
        click(&mut h, &state, "back");
    }
    all.sort();
    all.dedup();
    assert!(all.len() > 80, "{}", all.len());
    let broken: Vec<(&str, &String)> = all
        .iter()
        .filter_map(|t| breaks_text_rules(t).map(|why| (why, t)))
        .collect();
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn a_monster_is_decided_by_its_own_rule_then_a_name_rule_then_the_default() {
    let r = rules();
    assert_eq!(model::deciding(&r, "drudge skulker"), Some(0));
    assert_eq!(model::deciding(&r, "Olthoi Soldier"), Some(1));
    assert_eq!(model::deciding(&r, "Mosswart"), Some(2));
    assert_eq!(model::own(&r, "Olthoi Soldier"), None);
    let copy = model::copy_for(&r, "Olthoi Soldier");
    assert_eq!(
        (copy.name.as_str(), copy.part, copy.priority),
        ("Olthoi Soldier", false, 3)
    );
}

#[test]
fn what_a_rule_leaves_unsaid_shows_as_the_default_rows() {
    let mut r = rules();
    r[2].weapon = WeaponPick::Named("Fire Axe".into());
    r[2].off_hand = Some("shield".into());
    r[2].style = "melee".into();
    let shown = model::fought(&r, "Drudge Skulker");
    assert_eq!(shown.weapon, WeaponPick::Named("Fire Axe".into()));
    assert_eq!(shown.off_hand.as_deref(), Some("shield"));
    assert_eq!(shown.style, "melee");
    // A weapon of the rule's own wins over the DEFAULT row's way of fighting.
    r[0].weapon = WeaponPick::Named("Ivory Wand".into());
    assert_eq!(model::fought(&r, "Drudge Skulker").style, "");
    // A copy made for a monster that follows DEFAULT leaves these to it still.
    let copy = model::copy_for(&r, "Mosswart");
    assert_eq!(copy.weapon, WeaponPick::Default);
    assert!(copy.off_hand.is_none() && copy.style.is_empty());
}

#[test]
fn priorities_are_shown_and_typed_as_rynthai_writes_them() {
    assert_eq!(model::priority_shown(-1), "0");
    assert_eq!(model::priority_shown(0), "last");
    assert_eq!(model::priority_typed(" last "), Some(0));
    assert_eq!(model::priority_typed("-3"), Some(-1));
    assert_eq!(model::priority_typed("12"), Some(12));
    assert_eq!(model::priority_typed("x"), None);
    assert_eq!(model::priority_step(-1, true), 1);
    assert_eq!(model::priority_step(1, false), -1);
    assert_eq!(model::priority_step(999, true), 999);
}

/// An instrument: the window as a character would have it, its list with the name rules open, a
/// list and the debuffs popup, and a monster's detail, into
/// `<PYREAL_UI_SHOTS>/monsters-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_monsters_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = GameState {
        blips: vec![blip(7, "Mosswart"), blip(8, "Drudge Skulker")],
        ..in_world()
    };
    let mut shown = page(Some((7, "Mosswart")));
    shown.weapons = vec![
        "Atlan Fire Axe".into(),
        "Ivory Wand".into(),
        "Piercing Atlatl".into(),
    ];
    shown.rules = vec![
        RuleView {
            weapon: WeaponPick::Named("Atlan Fire Axe".into()),
            debuffs: vec!["imperil".into(), "vulnerability".into()],
            height: Some("low".into()),
            power: "85".into(),
            kite: Some(true),
            pet_damage: Some("fire".into()),
            custom_debuffs: vec!["Clumsiness Other".into()],
            off_hand_item: Some("Kite Shield".into()),
            ..rule("Drudge Skulker", false, 5)
        },
        RuleView {
            damage: Some("fire".into()),
            style: "war".into(),
            shapes: vec!["arc".into(), "ring".into()],
            second_vulnerability: Some("cold".into()),
            expression: "maxhp > 500".into(),
            ..rule("Olthoi", true, 250)
        },
        rule("Virindi", false, -1),
        RuleView {
            debuffs: vec!["imperil".into()],
            ..rule("", false, 1)
        },
    ];
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
        (ColourScheme::Horizon, "custom"),
    ] {
        let (mut h, art) = harness_and_art(scheme);
        if name == "custom" {
            use pyreal_horizon::rynth_colours::{COLOUR_KEYS, THEME_KEY};
            h.ui.options.rynth_colours.set(THEME_KEY, "custom");
            for (key, colour) in COLOUR_KEYS.iter().zip([
                "#5BD6C8", "#F0E070", "#141C24", "#0E141A", "#222E3A", "#3A4A5A", "#E6EEF4",
                "#8A9AA8",
            ]) {
                h.ui.options.rynth_colours.set(key, colour);
            }
        }
        h.frame(&state);
        h.ui.windows.automation.view.combat = shown.clone();
        h.ui.windows
            .monsters
            .by_name
            .insert("tusker".into(), tusker());
        h.ui.windows.open_by_name("monsters");
        for _ in 0..30 {
            h.frame(&state);
        }
        let mut known = facts();
        known.pets.summon = true;
        known.pets.monsters = 2;
        h.ui.windows.monster_rules.set_facts(known);
        click(&mut h, &state, "name rules");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("monsters-{name}-list.png")), &h, &art);
        click(&mut h, &state, "debuffs Drudge Skulker");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("monsters-{name}-debuffs.png")), &h, &art);
        click(&mut h, &state, "debuffs done");
        click(&mut h, &state, "monster Drudge Skulker");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("monsters-{name}-detail.png")), &h, &art);
        click(&mut h, &state, "back");
        click(&mut h, &state, "default");
        h.move_to(0.0, 0.0);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("monsters-{name}-default.png")), &h, &art);
    }
}

#[test]
fn a_rule_that_casts_no_spells_says_a_caster_only_debuffs_it() {
    let mut r = rule("Olthoi", true, 5);
    assert!(model::casts_line(&r).starts_with("If no spell shape is selected, only bolts are used"));
    r.spells = false;
    let line = model::casts_line(&r);
    assert!(line.contains("only debuffs"), "{line}");
    assert_eq!(breaks_text_rules(&line), None, "{line}");
}
