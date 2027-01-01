//! No two HUD elements' default places overlap, at the common screen sizes and every interface
//! scale each offers: with the HUD Layout editor open (every element shows, a sample where it has
//! nothing to show), and in play with a waypoint.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::waypoint::Waypoint;

use crate::Harness;

/// The screens players use most, in pixels.
const SCREENS: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
];

/// The sample player, in the world.
fn busy() -> GameState {
    let mut state = GameState::preview();
    state.host = "localhost".into();
    state.in_world = true;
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

/// Every bar at its tallest, in each stance: the most shortcut bar rows, with the fewest and the
/// most spell bar rows.
#[test]
fn no_two_hud_elements_overlap_with_three_action_bar_rows() {
    use pyreal_client_contract::combat_mode::{MAGIC, MELEE, MISSILE};
    const PEACE: u32 = 1;
    for screen in SCREENS {
        for step in pyreal_horizon::scale::ladder(screen) {
            for (mode, spell_rows) in [(PEACE, 1), (MELEE, 1), (MISSILE, 1), (MAGIC, 1), (MAGIC, 5)]
            {
                let state = GameState {
                    combat_mode: mode,
                    ..busy()
                };
                let what = format!("{screen:?} {step}, stance {mode}, {spell_rows} spell rows");
                let mut h = Harness::with_built_in_art();
                h.ui.options.scale = Some(step);
                h.ui.options.action_rows = 3;
                h.ui.windows.show_day_night(true);
                h.ui.windows.show_rynth_bar(true);
                h.ui.options.spell_rows = spell_rows;
                h.screen = screen;
                for laid_out in [false, true] {
                    if laid_out {
                        h.ui.windows.open(WindowId::Layout, 0.0);
                    }
                    h.frame(&state);
                    h.frame(&state);
                    let bad = overlaps(&h);
                    assert!(bad.is_empty(), "{what}, laid out {laid_out}: {bad:#?}");
                    for (name, r) in &h.ui.hud.layout.outlines {
                        assert!(r.y >= 0.0 && r.bottom() <= screen.1, "{what}: {name} {r:?}");
                    }
                }
                assert_eq!(h.ui.hud.drop_slots.len(), 36, "{what}");
            }
        }
    }
}

/// The interface on `screen` at interface scale `step`, with RynthSuite's Navigate offered.
fn on(screen: (f32, f32), step: f32, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.scale = Some(step);
    h.ui.windows.show_day_night(true);
    h.ui.windows.show_rynth_bar(true);
    h.screen = screen;
    h.frame(state);
    h
}

#[test]
fn no_two_hud_elements_default_places_overlap_at_common_sizes_and_scales() {
    let mut checked = 0;
    for screen in SCREENS {
        for step in pyreal_horizon::scale::ladder(screen) {
            // Laid out: every element shows.
            let state = busy();
            let mut h = on(screen, step, &state);
            h.ui.windows.open(WindowId::Layout, 0.0);
            h.frame(&state);
            h.frame(&state);
            let shown = names(&h);
            for name in [
                "waypoint",
                "minimap",
                "tracker",
                "split",
                "day-night",
                "rynth-bar",
            ] {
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
    // 1280x720 at 100%, 1920x1080 to 125%, 2560x1440 to 150%, 3840x2160 to 200%.
    assert_eq!(checked, 11);
}
