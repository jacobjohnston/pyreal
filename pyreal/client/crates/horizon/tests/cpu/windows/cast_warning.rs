//! RynthSuite's Out of components window: at the top of the screen while automation passed a spell
//! over for its components, and closed by OK.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::DrawList;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{GameState, Relation, Target};
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::automation::AutomationRequest;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;

use super::common::{breaks_text_rules, click_rect, in_world};
use crate::Harness;

fn fighting() -> GameState {
    GameState {
        target: Some(Target {
            id: ObjectId(0x8000_0811),
            name: "Drudge Ravener".into(),
            relation: Relation::Engaged,
            health: Some(0.6),
            ..Target::default()
        }),
        ..in_world()
    }
}

fn warned(scheme: ColourScheme, state: &GameState) -> (Harness, Arc<Art>) {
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
    assert!(h.ui.windows.cast_warning.rect.is_none());
    h.ui.windows.automation.view.cast_warning = Some((
        "Incantation of Strength Self".into(),
        "Auto-Buff casts a lower level of it instead.".into(),
    ));
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

#[test]
fn the_warning_names_the_spell_at_the_top_and_ok_closes_it() {
    let state = in_world();
    let (mut h, _) = warned(ColourScheme::Horizon, &state);
    let w = &h.ui.windows.cast_warning;
    let r = w.rect.expect("the window");
    assert!((r.x + r.w / 2.0 - 960.0).abs() <= 1.0, "{r:?}");
    assert!(r.y > 0.0 && r.y + r.h < 324.0, "{r:?}");
    let said = w.texts.join(" ");
    assert!(
        said.contains("Out of components: Incantation of Strength Self"),
        "{said}"
    );
    assert!(said.contains("Auto-Buff casts a lower level of it instead."));
    for t in w.texts.iter().filter(|t| !t.contains("lower level")) {
        assert_eq!(breaks_text_rules(t), None, "{t:?}");
    }
    let ok = w.controls.iter().find(|(l, _)| l == "OK").expect("OK").1;
    let asked = click_rect(&mut h, &state, ok);
    assert!(asked.is_empty(), "the world took the click: {asked:?}");
    assert_eq!(
        h.ui.windows.automation.take_requests(),
        [AutomationRequest::CloseCastWarning]
    );
    assert!(h.ui.windows.cast_warning.rect.is_none());
}

/// The target's name, health and debuffs stay in view in a fight.
#[test]
fn the_warning_stands_clear_of_the_target_bar() {
    let state = fighting();
    let (h, _) = warned(ColourScheme::Horizon, &state);
    let r = h.ui.windows.cast_warning.rect.expect("the window");
    let outlines = &h.ui.hud.layout.outlines;
    let (_, bar) = outlines.iter().find(|(n, _)| n == "target").expect("a bar");
    // Two rows of debuffs can stand under the bar.
    assert!(r.y > bar.y + bar.h + 45.0, "{r:?} {bar:?}");
}

/// A window under it doesn't take the click on OK.
#[test]
fn ok_is_pressed_over_an_open_window() {
    let state = in_world();
    let (mut h, _) = warned(ColourScheme::Horizon, &state);
    let ok = h.ui.windows.cast_warning.controls[0].1;
    h.ui.windows.open_by_name("map");
    h.frame(&state);
    let mid = (ok.x + ok.w / 2.0, ok.y + ok.h / 2.0);
    let under = h.ui.windows.rects(1.0).into_iter().any(|(id, r)| {
        id == WindowId::Map && r.x < mid.0 && mid.0 < r.x + r.w && r.y < mid.1 && mid.1 < r.y + r.h
    });
    assert!(under, "{:?} {ok:?}", h.ui.windows.rects(1.0));
    click_rect(&mut h, &state, ok);
    let asked = h.ui.windows.automation.take_requests();
    assert_eq!(asked, [AutomationRequest::CloseCastWarning]);
}

/// An instrument: the warning, into `<PYREAL_UI_SHOTS>/cast-warning-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_warning_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = fighting();
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let (h, art) = warned(scheme, &state);
        let to = dir.join(format!("cast-warning-{name}.png"));
        crate::ui_shots::write(&to, &h, &art);
    }
}
