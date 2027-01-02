//! RynthSuite's Dirty Fighting window: the rotation switched, its order and Then Attack chosen, and
//! the line on how it stands.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::automation::AutomationRequest;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_ui_kit::input::vk;

use super::common::{breaks_text_rules, click_rect, in_world, wheel_to_end};
use crate::Harness;

const ON: &str = "combat.dirty_fighting";
const ORDER: &str = "combat.dirty_order";
const THEN: &str = "combat.dirty_then";
const LINE: &str =
    "The rotation is on. The order is High, Medium, Low, then the attack height you \
                    set. Each hit has about a 25 percent chance. Drudge Ravener: High 14 seconds, \
                    Medium off, Low off. The next attack aims medium.";

fn opened(scheme: ColourScheme, state: &GameState, on: Option<bool>) -> (Harness, Arc<Art>) {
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
    let view = &mut h.ui.windows.automation.view;
    if let Some(on) = on {
        let on = if on { "yes" } else { "no" };
        for (key, value) in [(ON, on), (ORDER, "high,medium,low"), (THEN, "setting")] {
            view.knobs.insert(key, value.to_owned());
        }
        view.dirty_fighting = Some(LINE.into());
    }
    h.ui.windows.open_by_name("dirty-fighting");
    for _ in 0..3 {
        h.frame(state);
    }
    assert!(h.ui.windows.is_open(WindowId::DirtyFighting));
    let _ = h.ui.windows.automation.take_requests();
    (h, art)
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    let all = &h.ui.windows.dirty_fighting.controls;
    all.iter().find(|(l, _)| l == name).map(|(_, r)| *r)
}

fn press(h: &mut Harness, state: &GameState, name: &str) -> Vec<AutomationRequest> {
    let all = &h.ui.windows.dirty_fighting.controls;
    let r = find(h, name).unwrap_or_else(|| panic!("no {name:?} in {all:?}"));
    click_rect(h, state, r);
    h.ui.windows.automation.take_requests()
}

fn says(h: &Harness) -> String {
    h.ui.windows.dirty_fighting.texts.join(" ")
}

fn tip(h: &mut Harness, state: &GameState, name: &str) -> (String, Vec<String>) {
    let r = find(h, name).expect("the control");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for _ in 0..40 {
        h.frame(state);
    }
    let shown = h.ui.windows.tip();
    shown
        .map(|(t, lines)| (t.clone(), lines.clone()))
        .expect("a tooltip")
}

#[test]
fn the_rotation_its_order_and_then_attack_are_set() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(true));
    let knob = |key, v: &str| vec![AutomationRequest::Knob(key, v.to_owned())];
    // The list opens, a row picks and closes it, and the dropdown shows it at once.
    assert!(press(&mut h, &state, "Order").is_empty());
    assert_eq!(
        press(&mut h, &state, "pick Low, High"),
        knob(ORDER, "low,high")
    );
    assert!(find(&h, "pick Low, High").is_none());
    assert!(says(&h).contains("Low, High"));
    press(&mut h, &state, "Then Attack");
    assert_eq!(press(&mut h, &state, "pick High"), knob(THEN, "high"));

    assert_eq!(press(&mut h, &state, "rotation"), knob(ON, "no"));
    assert!(press(&mut h, &state, "Order").is_empty());
    assert!(find(&h, "pick Low, High").is_none(), "greyed while off");
    assert_eq!(press(&mut h, &state, "rotation"), knob(ON, "yes"));
}

#[test]
fn escape_closes_the_open_list_before_the_window() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(true));
    press(&mut h, &state, "Order");
    assert!(find(&h, "pick Low only").is_some());
    h.input.keys = vec![vk::ESCAPE];
    h.frame(&state);
    h.input.keys.clear();
    h.frame(&state);
    assert!(find(&h, "pick Low only").is_none());
    assert!(h.ui.windows.is_open(WindowId::DirtyFighting));
}

#[test]
fn the_window_shows_how_the_rotation_stands_or_why_it_cannot() {
    let state = in_world();
    let (h, _) = opened(ColourScheme::Horizon, &state, Some(true));
    assert!(says(&h).contains(LINE), "{}", says(&h));
    // With no character's settings the switch is greyed and says why.
    let (mut h, _) = opened(ColourScheme::Horizon, &state, None);
    assert!(says(&h).contains("Reading your skills\u{2026}"));
    assert!(press(&mut h, &state, "rotation").is_empty());
}

#[test]
fn the_windows_words_follow_the_text_rules() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(true));
    let mut all = vec![says(&h)];
    for name in ["Order", "Then Attack"] {
        let (title, lines) = tip(&mut h, &state, name);
        all.push(title);
        all.extend(lines);
    }
    for t in &all {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} breaks the text rules: {why}");
        }
    }
}

/// An instrument: the window, its list open and the rotation off, into
/// `<PYREAL_UI_SHOTS>/dirty-fighting-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_dirty_fighting_for_a_person_to_look_at() {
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
        let (mut h, art) = opened(scheme, &state, Some(true));
        let to = |what: &str| dir.join(format!("dirty-fighting-{name}{what}.png"));
        crate::ui_shots::write(&to(""), &h, &art);
        press(&mut h, &state, "Order");
        crate::ui_shots::write(&to("-list"), &h, &art);
        let (h, art) = opened(scheme, &state, Some(false));
        crate::ui_shots::write(&to("-off"), &h, &art);
    }
}

#[test]
fn a_page_longer_than_the_window_starts_at_its_top_and_scrolls() {
    let state = in_world();
    let (mut h, _) = opened(ColourScheme::Horizon, &state, Some(true));
    h.ui.windows.automation.view.dirty_fighting = Some(LINE.repeat(12));
    h.frame(&state);
    let bar = find(&h, "scroll").expect("a scroll bar");
    assert_eq!(find(&h, "rotation").expect("the switch").y, bar.y);
    wheel_to_end(&mut h, &state, bar);
    assert!(find(&h, "rotation").is_none_or(|r| r.bottom() < bar.y));
}
