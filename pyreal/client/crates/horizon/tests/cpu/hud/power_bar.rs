//! The power bar in a fighting stance: the attack heights stacked high to low over its right end
//! at the end of the hotbars' span, each a button that attacks at its height, and the gauge's aim settling on
//! its marks.

use pyreal_client_contract::combat_mode::{MELEE, MISSILE};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::GameState;

use crate::Harness;

fn fighting(mode: u32) -> GameState {
    let mut state = GameState::preview();
    state.in_world = true;
    state.combat_mode = mode;
    state.combat_bar.requested_attack_height = 2;
    state.combat_bar.desired_power = 0.5;
    state
}

/// The hotbars' span at 1920 by 1080: its left edge and width.
const SPAN: (f32, f32) = (685.0, 550.0);
/// The middle of the gauge's height.
const MID: f32 = 1080.0 - 138.0 + 8.0;

/// The middle of the height button in `row` (0 high, 1 medium, 2 low), the low one ending 14.5
/// over the gauge: 8 clear of its marks.
fn height_button(row: f32) -> (f32, f32) {
    let column = SPAN.0 + SPAN.1 - 104.0;
    let low = MID - 8.0 - 14.5 - 12.0;
    (column + 52.0, low - (2.0 - row) * 26.0)
}

/// The tooltip shown with the pointer at `at`.
fn tip_at(h: &mut Harness, state: &GameState, at: (f32, f32)) -> (String, Vec<String>) {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.frame(state);
    let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    (title.to_owned(), lines.to_vec())
}

/// What a click at `at` asks for.
fn click(h: &mut Harness, state: &GameState, at: (f32, f32), shift: bool) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.input.shift = shift;
    h.press();
    let mut asked = h.frame(state).requests;
    h.release();
    asked.extend(h.frame(state).requests);
    h.input.shift = false;
    asked
}

/// High, Medium and Low stand stacked top to bottom over the span's right end, each naming where
/// the blow or the shot lands, and a click on one attacks at its height.
#[test]
fn the_attack_heights_stack_high_to_low_and_a_click_attacks_at_its_height() {
    for (mode, titles) in [
        (MELEE, ["Attack High", "Attack Medium", "Attack Low"]),
        (MISSILE, ["Aim High", "Aim Medium", "Aim Low"]),
    ] {
        let state = fighting(mode);
        let mut h = Harness::with_built_in_art();
        assert_eq!(h.ui.layout_scale(h.screen), 1.0);
        for (row, (title, height)) in titles.iter().zip([1, 2, 3]).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let at = height_button(row as f32);
            let (shown, lines) = tip_at(&mut h, &state, at);
            assert_eq!(&shown, title, "mode {mode} row {row}");
            assert!(lines[0].contains("land"), "{lines:?}");
            let asked = click(&mut h, &state, at, false);
            assert!(
                asked.contains(&UiRequest::CombatSetAttackHeight { height }),
                "mode {mode} row {row}: {asked:?}"
            );
        }
    }
}

/// A click on the gauge near a mark sets the aim on the mark, and with Shift held where it was
/// clicked; the right end is named Power in melee and Accuracy with a bow.
#[test]
fn the_aim_settles_on_the_gauge_s_marks_unless_shift_is_held() {
    let state = fighting(MELEE);
    let mut h = Harness::with_built_in_art();
    // The fill runs inside the gauge's frame ends, 11.2 pixels in at this size.
    let (x0, x1) = (SPAN.0 + 11.2, SPAN.0 + SPAN.1 - 11.2);
    let near_half = x0 + (x1 - x0) * 0.52;
    let (title, _) = tip_at(&mut h, &state, (near_half, MID));
    assert_eq!(title, "Attack power");
    let set = |asked: &[UiRequest]| {
        asked.iter().find_map(|r| match r {
            UiRequest::CombatSetDesiredPower { position } => Some(*position),
            _ => None,
        })
    };
    assert_eq!(
        set(&click(&mut h, &state, (near_half, MID), false)),
        Some(500)
    );
    assert_eq!(
        set(&click(&mut h, &state, (near_half, MID), true)),
        Some(520)
    );
    let between = x0 + (x1 - x0) * 0.6;
    assert_eq!(
        set(&click(&mut h, &state, (between, MID), false)),
        Some(600)
    );
    let (title, _) = tip_at(&mut h, &fighting(MISSILE), (near_half, MID));
    assert_eq!(title, "Accuracy");
}
