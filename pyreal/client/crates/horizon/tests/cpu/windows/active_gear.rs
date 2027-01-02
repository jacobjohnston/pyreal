//! RynthSuite's Active Gear window: a row a worn item, the reason and the spells on hover, and
//! Check Items asked of the run controller.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::automation::{AutomationRequest, GearRow, GearState, GearView};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;

use super::common::{breaks_text_rules, click_rect, in_world, wheel_to_end};
use crate::Harness;

fn row(name: &str, slot: &str, state: GearState, reason: &str) -> GearRow {
    GearRow {
        name: name.into(),
        slot: slot.into(),
        state,
        reason: reason.into(),
        mana: "?".into(),
        time_left: "?".into(),
        spells: "?".into(),
        ..GearRow::default()
    }
}

/// A character's worn items: on, on in part, off for each reason, and not known.
fn gear() -> GearView {
    let read = |r: GearRow, mana: &str, left: &str, spells: &[(&str, bool)]| GearRow {
        mana: mana.into(),
        time_left: left.into(),
        spells: format!(
            "{}/{} on",
            spells.iter().filter(|s| s.1).count(),
            spells.len()
        ),
        spell_list: spells.iter().map(|(n, on)| ((*n).into(), *on)).collect(),
        ..r
    };
    let rows = vec![
        read(
            row(
                "Amuli Shadow Coat",
                "Chest",
                GearState::On,
                "2 of 3 spells seen",
            ),
            "1,642 / 2,000",
            "9 h 7 min",
            &[
                ("Impenetrability VI", true),
                ("Major Coordination", true),
                ("Minor Flame Ward", false),
            ],
        ),
        GearRow {
            mana_low: true,
            time_short: true,
            ..read(
                row("Olthoi Helm", "Head", GearState::On, ""),
                "46 / 1,500",
                "12 min",
                &[("Impenetrability V", true)],
            )
        },
        GearRow {
            mana_low: true,
            time_short: true,
            ..read(
                row(
                    "Gold Necklace of the Unyielding Defender of Cragstone",
                    "Neck",
                    GearState::Off,
                    "out of mana",
                ),
                "0 / 1,200",
                "0 min",
                &[("Strength Self VI", false), ("Focus Self VI", false)],
            )
        },
        read(
            row(
                "Silver Bracelet",
                "Left Wrist",
                GearState::Off,
                "needs Arcane Lore 268, you have 214",
            ),
            "980 / 980",
            "5 h 26 min",
            &[("Endurance Self VI", false)],
        ),
        row(
            "Ivory Ring",
            "Left Ring",
            GearState::Unknown,
            "not identified yet",
        ),
        read(
            row(
                "Cloak",
                "Cloak",
                GearState::On,
                "casts its spell when it triggers",
            ),
            "-",
            "-",
            &[("Cloaked in Skill", true)],
        ),
    ];
    GearView {
        rows,
        summary: "3 of 6 items active, 1 unknown, off: Neck (out of mana), Left Wrist (needs \
                  Arcane Lore 268, you have 214), lowest: Head 12 min"
            .into(),
        readable: true,
        checking: None,
    }
}

fn opened(scheme: ColourScheme, state: &GameState, gear: Option<GearView>) -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
    let options = HorizonOptions {
        colour_scheme: scheme,
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.frame(state);
    h.ui.windows.automation.view.gear = gear;
    h.ui.windows.open_by_name("active-gear");
    for _ in 0..3 {
        h.frame(state);
    }
    assert!(h.ui.windows.is_open(WindowId::ActiveGear));
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn control(h: &Harness, name: &str) -> Rect {
    let all = &h.ui.windows.gear_controls;
    let found = all.iter().find(|(l, _)| l == name);
    found.unwrap_or_else(|| panic!("no {name:?} in {all:?}")).1
}

/// The tooltip over the control `name`: its title and its lines.
fn tip(h: &mut Harness, state: &GameState, name: &str) -> (String, Vec<String>) {
    let r = control(h, name);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for _ in 0..40 {
        h.frame(state);
    }
    let shown = h.ui.windows.tip();
    shown
        .map(|(t, lines)| (t.clone(), lines.clone()))
        .expect("a tooltip")
}

fn shows(h: &Harness, text: &str) -> bool {
    h.ui.windows.gear_texts.iter().any(|t| t == text)
}

#[test]
fn a_row_shows_an_items_state_and_its_reason_and_spells_on_hover() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(gear()));
    for text in ["Olthoi Helm", "Head", "46 / 1,500", "12 min", "1/1 on", "?"] {
        assert!(shows(&h, text), "{text} in {:?}", h.ui.windows.gear_texts);
    }
    let texts = &h.ui.windows.gear_texts;
    for (state, n) in [("Yes", 3), ("No", 2)] {
        assert_eq!(texts.iter().filter(|t| *t == state).count(), n, "{state}");
    }

    let (title, lines) = tip(&mut h, &state, "active 3");
    assert_eq!(title, "Silver Bracelet");
    assert!(
        lines[0].contains("Not active: needs Arcane Lore 268, you have 214"),
        "{lines:?}"
    );
    let (_, lines) = tip(&mut h, &state, "active 4");
    assert!(lines[0].contains("Can't tell yet: not identified yet"));
    // A name cut short is whole in its tooltip.
    let name = &gear().rows[2].name;
    assert!(!shows(&h, name));
    assert_eq!(&tip(&mut h, &state, "item 2").0, name);
    let (_, lines) = tip(&mut h, &state, "spells 0");
    let spells: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(spells.len(), 3, "{lines:?}");
    assert!(spells[0].starts_with("on") && spells[2].starts_with("--"));
}

#[test]
fn check_items_asks_once_and_shows_how_far_it_is() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(gear()));
    let key = control(&h, "Check Items");
    click_rect(&mut h, &state, key);
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(asked, [AutomationRequest::CheckGear]);

    h.ui.windows.automation.view.gear = Some(GearView {
        checking: Some((2, 6)),
        ..gear()
    });
    h.frame(&state);
    assert!(shows(&h, "Identifying worn items: 2 of 6 asked\u{2026}"));
    click_rect(&mut h, &state, key);
    assert!(h.ui.windows.automation.take_requests().is_empty());
}

#[test]
fn an_empty_window_says_why() {
    let state = in_world();
    let none = GearView {
        summary: "No worn items with spells.".into(),
        readable: true,
        ..GearView::default()
    };
    for (view, text) in [
        (None, "Active Gear shows once you are in the world."),
        (Some(GearView::default()), "Reading your gear\u{2026}"),
        (Some(none), "No worn items with spells."),
    ] {
        let (h, _) = opened(ColourScheme::Horizon, &state, view);
        assert!(shows(&h, text), "{text} in {:?}", h.ui.windows.gear_texts);
    }
    let unreadable = GearView {
        readable: false,
        ..gear()
    };
    let (h, _) = opened(ColourScheme::Horizon, &state, Some(unreadable));
    let note = "Your enchantments can't be read yet, so only mana and requirements are judged.";
    assert!(shows(&h, note));
}

#[test]
fn the_windows_words_follow_the_text_rules() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(gear()));
    // The rows and the summary are the character's own, with real times in them.
    let mut all = Vec::new();
    for name in ["info", "Check Items", "item 0"] {
        let (title, lines) = tip(&mut h, &state, name);
        all.push(title);
        all.extend(lines);
    }
    for t in all.iter().filter(|t| t.chars().count() > 1) {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} breaks the text rules: {why}");
        }
    }
}

/// An instrument: the window with a reason shown, in Pyreal's two schemes, into
/// `<PYREAL_UI_SHOTS>/active-gear-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_active_gear_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = in_world();
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let (mut h, art) = opened(scheme, &state, Some(gear()));
        crate::ui_shots::write(&dir.join(format!("active-gear-{name}.png")), &h, &art);
        let _ = tip(&mut h, &state, "active 0");
        crate::ui_shots::write(&dir.join(format!("active-gear-{name}-hover.png")), &h, &art);
        let _ = tip(&mut h, &state, "info");
        crate::ui_shots::write(&dir.join(format!("active-gear-{name}-info.png")), &h, &art);
    }
}

#[test]
fn a_list_longer_than_the_window_starts_at_its_first_row_and_scrolls_to_its_last() {
    let state = in_world();
    let mut view = gear();
    view.rows = (0..20).map(|_| view.rows[0].clone()).collect();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(view));
    let bar = control(&h, "scroll");
    assert_eq!(control(&h, "item 0").y, bar.y);
    wheel_to_end(&mut h, &state, bar);
    assert!((control(&h, "item 19").bottom() - bar.bottom()).abs() < 1.0);
}
