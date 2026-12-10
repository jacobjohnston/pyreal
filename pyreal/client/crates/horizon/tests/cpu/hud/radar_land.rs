//! The land under the radar: the world from above once its picture comes, and nothing before it
//! or while the world is hidden for a portal.

use std::sync::Arc;

use pyreal_client_contract::overlay::AbovePicture;
use pyreal_horizon::ui::awareness::MiniMap;
use pyreal_horizon::ui::game::GameState;

use crate::Harness;

fn outdoors() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        here: Some(pyreal_horizon::ui::panels::map::spot_in(
            0xA9B4_0023,
            96.0,
            60.0,
        )),
        cell: Some(0xA9B4_0023),
        local: Some((96.0, 60.0, 0.0)),
        ..GameState::default()
    }
}

#[test]
fn the_radar_shows_no_land_until_the_picture_from_above_comes_and_none_in_a_portal() {
    let mut state = outdoors();
    let mut h = Harness::with_built_in_art();
    h.ui.options.awareness.mini_map = MiniMap::Outdoors;
    h.frame(&state);
    // Asked for, and nothing drawn while it is on its way: not the map's land.
    let ask =
        h.ui.hud
            .above_ask
            .take()
            .expect("the picture from above asked for");
    assert!(!h.ui.hud.radar_ground_drawn());

    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a test picture.
    let bgra = vec![0x80; (ask.size * ask.size * 4) as usize];
    state.above = Some(Arc::new(AbovePicture {
        ask,
        drawn: 1,
        bgra: bgra.clone(),
    }));
    h.frame(&state);
    assert!(h.ui.hud.radar_ground_drawn(), "the picture under the radar");

    // In a portal the picture is let go, nothing is asked for and nothing is drawn.
    h.ui.hud.above_ask = None;
    let portal = GameState {
        teleporting: true,
        ..state.clone()
    };
    h.frame(&portal);
    assert_eq!(h.ui.hud.above_ask, None);
    assert!(!h.ui.hud.radar_ground_drawn());

    // Back in the world it is asked for again.
    h.frame(&state);
    assert_eq!(h.ui.hud.above_ask.take(), Some(ask));
}

/// A kind left out under Marker Visibility is not drawn and takes no click; the rest are.
#[test]
fn a_kind_left_off_the_radar_is_not_there_to_click() {
    use pyreal_client_contract::UiRequest;
    use pyreal_horizon::ui::awareness::Mark;
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let state = GameState {
        blips: vec![Blip {
            id: ObjectId(7),
            dx: 0.0,
            dy: 0.5,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: "Drudge Skulker".into(),
        }],
        ..outdoors()
    };
    for shown in [true, false] {
        let mut h = Harness::with_built_in_art();
        h.ui.options.awareness.mini_map = MiniMap::Off;
        if !shown {
            h.ui.options.awareness.set("radar-show-monsters", "false");
            assert!(!h.ui.options.awareness.shows(Mark::Monster));
        }
        h.frame(&state);
        let k = h.ui.layout_scale(h.screen);
        let d = 196.0 * k;
        let centre = (h.screen.0 - d - 26.0 * k + d / 2.0, 44.0 * k + d / 2.0);
        h.move_to(centre.0, centre.1);
        h.frame(&state);
        h.press();
        let mut out = h.frame(&state);
        h.release();
        out.requests.extend(h.frame(&state).requests);
        let selected = out
            .requests
            .iter()
            .any(|q| matches!(q, UiRequest::Select(id) if *id == ObjectId(7)));
        assert_eq!(selected, shown, "shown {shown}");
    }
}
