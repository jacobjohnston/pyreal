//! No two HUD elements' default places overlap, at the common screen sizes and every interface
//! scale each offers: with the HUD Layout editor open (every element shows, a sample where it has
//! nothing to show), and in play with a waypoint and a trip.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::travel::{Step, StepKind};
use pyreal_horizon::ui::waypoint::Waypoint;

use crate::Harness;

/// The screens players use most, in pixels.
const SCREENS: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
];

/// The sample player, with a waypoint far to the north-east and a trip under way.
fn busy() -> GameState {
    let mut state = GameState::preview();
    state.host = "localhost".into();
    state.in_world = true;
    state.travel.going = true;
    state.travel.steps = vec![
        Step {
            kind: StepKind::Walk,
            text: "Walk to the portal.".into(),
            detail: None,
        },
        Step {
            kind: StepKind::Portal,
            text: "Use the Shoushi portal.".into(),
            detail: None,
        },
    ];
    state.travel.step = 1;
    state.travel.seconds = 300.0;
    state
}

/// Each pair of elements whose outlines overlap this frame.
fn overlaps(h: &Harness) -> Vec<String> {
    let o = &h.ui.hud.layout.outlines;
    let mut out = Vec::new();
    for (i, (a, ra)) in o.iter().enumerate() {
        for (b, rb) in &o[i + 1..] {
            if overlap(ra, rb) {
                out.push(format!("{a} {ra:?} and {b} {rb:?}"));
            }
        }
    }
    out
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn names(h: &Harness) -> Vec<String> {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .map(|(n, _)| n.clone())
        .collect()
}

/// The interface on `screen` at interface scale `step`, its waypoint set and Travel offered.
fn on(screen: (f32, f32), step: f32, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.scale = Some(step);
    h.screen = screen;
    h.ui.windows.travel.enabled = true;
    h.ui.hud.walk_to.enabled = true;
    h.frame(state);
    h
}

#[test]
fn no_two_hud_elements_default_places_overlap_at_common_sizes_and_scales() {
    let mut checked = 0;
    for screen in SCREENS {
        for step in pyreal_horizon::scale::ladder(screen) {
            // Laid out: every element shows.
            let state = GameState {
                travel: Default::default(),
                ..busy()
            };
            let mut h = on(screen, step, &state);
            h.ui.windows.open(WindowId::Layout, 0.0);
            h.frame(&state);
            h.frame(&state);
            let shown = names(&h);
            for name in ["waypoint", "minimap", "tracker", "split"] {
                assert!(
                    shown.iter().any(|n| n == name),
                    "{name} at {screen:?} {step}"
                );
            }
            let bad = overlaps(&h);
            assert!(bad.is_empty(), "laid out at {screen:?} {step}: {bad:#?}");
            // In play: the card under the radar, the trackers under it.
            let state = busy();
            let mut h = on(screen, step, &state);
            h.ui.windows.waypoints.set(Waypoint {
                ns: 45.0,
                ew: 40.0,
                name: Some("Shoushi".into()),
            });
            h.ui.options.experience_tracker = true;
            h.frame(&state);
            h.frame(&state);
            let shown = names(&h);
            for name in ["waypoint", "xp-tracker"] {
                assert!(
                    shown.iter().any(|n| n == name),
                    "{name} in play at {screen:?} {step}"
                );
            }
            let bad = overlaps(&h);
            assert!(bad.is_empty(), "in play at {screen:?} {step}: {bad:#?}");
            checked += 1;
        }
    }
    // 1280x720 and 1920x1080 at 100%, 2560x1440 to 150%, 3840x2160 to 200%.
    assert_eq!(checked, 7);
}
