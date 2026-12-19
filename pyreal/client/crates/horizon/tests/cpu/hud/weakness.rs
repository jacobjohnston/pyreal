//! The weakness table's row in the interface: the selected monster's tooltip on the target bar
//! and the line on the Journal's Spawns tab, in the words the table's rows can give.

use pyreal_automation::weakness::{words, Origin, Shares};
use pyreal_horizon::ui::game::{Blip, BlipKind, GameState, Relation, Target};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};
use pyreal_primitives::ObjectId;

use crate::Harness;

const PROWLER: ObjectId = ObjectId(0x8000_0101);

/// Why `text` breaks the interface's text rules (a dash, contrast framing, a unit for a name).
fn breaks_text_rules(text: &str) -> Option<&'static str> {
    let lower = format!(" {} ", text.to_lowercase());
    if text.contains('\u{2014}') || text.contains('\u{2013}') || text.contains(" - ") {
        return Some("a dash");
    }
    for frame in [", not ", " rather than ", " instead of ", " but not "] {
        if lower.contains(frame) {
            return Some("contrast framing");
        }
    }
    for unit in ["(m)", "(s)", "(%)", "%", " min ", " sec ", " ms "] {
        if lower.contains(unit) {
            return Some("a unit for a name");
        }
    }
    None
}

fn facing_a_prowler() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        coords: Some((40.8, 33.5)),
        target: Some(Target {
            id: PROWLER,
            name: "Drudge Prowler".into(),
            relation: Relation::Hostile,
            health: Some(0.5),
            ..Target::default()
        }),
        blips: vec![Blip {
            id: PROWLER,
            dx: 10.0,
            dy: 0.0,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: "Drudge Prowler".into(),
        }],
        ..GameState::default()
    }
}

/// Over the target bar at 1920x1080: its name line and bar sit under the parameter bar.
fn over_the_target_bar(h: &mut Harness) {
    h.move_to(1000.0, 70.0);
}

#[test]
fn the_target_bar_s_tooltip_says_what_the_weakness_table_has_for_the_selected_monster() {
    let mut h = Harness::with_built_in_art();
    let state = facing_a_prowler();
    over_the_target_bar(&mut h);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None, "no row, no tooltip");
    h.ui.hud.target_weakness = Some((PROWLER, "Weak to fire and acid.".into()));
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("the monster's tooltip");
    assert_eq!(title, "Drudge Prowler");
    assert_eq!(lines, ["Weak to fire and acid.".to_owned()]);
    // A row for another creature is not this one's.
    h.ui.hud.target_weakness = Some((ObjectId(0x8000_0102), "Weak to cold.".into()));
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
    // Away from the bar, none.
    h.ui.hud.target_weakness = Some((PROWLER, "Weak to fire and acid.".into()));
    h.move_to(400.0, 600.0);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
}

#[test]
fn the_spawns_tab_shows_the_chosen_creature_s_row_above_its_blows() {
    let mut h = Harness::with_built_in_art();
    let state = facing_a_prowler();
    h.frame(&state);
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    h.ui.windows.choose_monster("Drudge Prowler");
    assert_eq!(h.ui.windows.chosen_monster(), Some("Drudge Prowler"));
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_weakness_drawn(), None);
    h.ui.windows.set_monster_weakness(
        "Drudge Prowler",
        Some("Weak to fire. Learned from your own fights.".into()),
    );
    h.frame(&state);
    assert_eq!(
        h.ui.windows.monster_weakness_drawn(),
        Some("Weak to fire. Learned from your own fights.")
    );
    // Another creature's row is not drawn for this one, and the Loot Drops page draws none.
    h.ui.windows
        .set_monster_weakness("Drudge Slinker", Some("Weak to cold.".into()));
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_weakness_drawn(), None);
    h.ui.windows
        .set_monster_weakness("Drudge Prowler", Some("Weak to cold.".into()));
    h.ui.windows.show_monster_loot(true);
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_weakness_drawn(), None);
}

#[test]
fn every_sentence_a_row_can_give_follows_the_text_rules() {
    let mut said = Vec::new();
    let rows: Vec<[f32; 8]> = vec![
        [1.0; 8],
        [0.5, 0.5, 0.5, 1.2, 0.5, 1.15, 0.5, 0.5],
        [1.4, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5],
        [0.5, 0.5, 1.0, 1.0, 1.0, 1.0, 0.5, 0.5],
        [0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 2.0],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ];
    for r in rows {
        for o in [
            Origin::World,
            Origin::Pyreal,
            Origin::Learned,
            Origin::Seeded,
            Origin::Species,
        ] {
            said.push(words(&Shares::known(r, r), o));
        }
    }
    for s in &said {
        assert_eq!(breaks_text_rules(s), None, "{s}");
        assert!(s.ends_with('.'), "{s}");
        assert!(
            !s.contains("percent") && !s.contains("share"),
            "names, not numbers: {s}"
        );
    }
    assert!(said.contains(&"Weak to fire and acid.".to_owned()));
    assert!(said.contains(&"Weak to nether.".to_owned()));
    assert!(said.contains(&"Weak to slashing. Judged from others of its kind.".to_owned()));
}

/// Show Monster Weaknesses off: neither the target bar's tooltip nor the Spawns tab says what gets
/// through; on again, both do.
#[test]
fn show_monster_weaknesses_off_leaves_the_weakness_out_of_the_tooltip_and_the_spawns_tab() {
    let mut h = Harness::with_built_in_art();
    let state = facing_a_prowler();
    over_the_target_bar(&mut h);
    h.ui.hud.target_weakness = Some((PROWLER, "Weak to fire and acid.".into()));
    h.frame(&state);
    assert!(h.ui.hud.shown_tip().is_some(), "on by default");
    h.ui.options.monster_weaknesses = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.shown_tip(), None);
    h.move_to(400.0, 600.0);
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    h.ui.windows.choose_monster("Drudge Prowler");
    h.ui.windows
        .set_monster_weakness("Drudge Prowler", Some("Weak to fire.".into()));
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_weakness_drawn(), None);
    h.ui.options.monster_weaknesses = true;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.windows.monster_weakness_drawn(), Some("Weak to fire."));
}
