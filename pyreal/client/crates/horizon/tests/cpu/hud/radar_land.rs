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

/// A Mule or a summon the world keeps off the game's radar is on it to point at and click, by its
/// kind's box and where the world allows it, and Tab still passes it over.
#[test]
fn a_summon_kept_off_the_game_s_radar_is_there_to_click_but_not_to_tab_to() {
    use pyreal_client_contract::UiRequest;
    use pyreal_horizon::ui::awareness::MARKERS_FEATURE;
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let summon = Blip {
        id: ObjectId(8),
        dx: 0.0,
        dy: 0.5,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: "Tester's Wisp".into(),
    };
    let state = GameState {
        targets: vec![summon.clone()],
        pets_near: [(summon.id, false)].into(),
        radar_pets: vec![summon],
        ..outdoors()
    };
    assert_eq!(pyreal_horizon::ui::hud::tab_target(&state, true), None);
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.features.insert(
        MARKERS_FEATURE.to_owned(),
        pyreal_plugin_api::FeatureRule::Deny,
    );
    let refused = GameState {
        world_policy: Arc::new(policy),
        ..state.clone()
    };
    for (state, box_ticked, shown) in [
        (&state, true, true),
        (&state, false, false),
        (&refused, true, false),
    ] {
        let mut h = Harness::with_built_in_art();
        h.ui.options.awareness.mini_map = MiniMap::Off;
        // Its own box, and not Monsters, leaves it out.
        h.ui.options.awareness.set("radar-show-monsters", "false");
        if !box_ticked {
            h.ui.options.awareness.set("radar-show-other-pets", "false");
        }
        h.frame(state);
        let k = h.ui.layout_scale(h.screen);
        let d = 196.0 * k;
        h.move_to(h.screen.0 - d - 26.0 * k + d / 2.0, 44.0 * k + d / 2.0);
        h.frame(state);
        h.press();
        let mut out = h.frame(state);
        h.release();
        out.requests.extend(h.frame(state).requests);
        let selected = out
            .requests
            .iter()
            .any(|q| matches!(q, UiRequest::Select(id) if *id == ObjectId(8)));
        assert_eq!(selected, shown, "ticked {box_ticked}");
    }
}

/// The player's own Mule or summon has a ring about its marker, and another player's has none.
#[test]
fn the_player_s_own_summon_is_ringed_on_the_radar_and_another_player_s_is_not() {
    use pyreal_horizon::ui::awareness::OWN_GROUND;
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let summon = Blip {
        id: ObjectId(8),
        dx: 5.0,
        dy: 5.0,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: "Tester's Wisp".into(),
    };
    for own in [true, false] {
        // On the game's radar already, or kept off it.
        for kept_off in [true, false] {
            let mut state = GameState {
                targets: vec![summon.clone()],
                pets_near: [(summon.id, own)].into(),
                ..outdoors()
            };
            if kept_off {
                state.radar_pets = vec![summon.clone()];
            } else {
                state.blips = vec![summon.clone()];
            }
            let mut h = Harness::with_built_in_art();
            h.ui.options.awareness.mini_map = MiniMap::Off;
            h.frame(&state);
            let ringed = h.list.quads.iter().any(|q| q.colour == OWN_GROUND);
            assert_eq!(ringed, own, "kept off {kept_off}");
        }
    }
}

/// The middle of the radar, its radius to the rim's land and its - and + buttons.
fn radar(h: &Harness) -> ((f32, f32), f32, [(f32, f32); 2]) {
    let k = h.ui.layout_scale(h.screen);
    let d = 196.0 * k;
    let (x, y) = (h.screen.0 - d - 26.0 * k, 44.0 * k);
    let plus = (x + d - 18.0 * k, y + d - 46.0 * k);
    (
        (x + d / 2.0, y + d / 2.0),
        d / 2.0 - 16.0 * k,
        [(plus.0, plus.1 + 26.0 * k), plus],
    )
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// The - button goes four doublings out over the land, to 1,200 m, and stops there; with no land
/// under the radar, or in a dungeon, it stops at the radar's own reach.
#[test]
fn the_radar_zooms_out_to_sixteen_times_its_reach_over_the_land_alone() {
    let state = outdoors();
    let mut h = Harness::with_built_in_art();
    h.ui.options.awareness.mini_map = MiniMap::Outdoors;
    h.frame(&state);
    let across = |h: &Harness| h.ui.hud.above_ask.expect("asked for").across;
    let [minus, plus] = radar(&h).2;
    let mut widths = vec![across(&h)];
    for _ in 0..5 {
        click(&mut h, &state, minus);
        widths.push(across(&h));
    }
    assert_eq!(widths, [225.0, 450.0, 875.0, 1725.0, 3450.0, 3450.0]);
    // Back in a step at a time, to a quarter of the reach.
    for _ in 0..7 {
        click(&mut h, &state, plus);
    }
    assert_eq!(across(&h), 75.0);

    // Without the land the same clicks go no further than the reach: the one ring in it stays.
    let pet = |state: &GameState, clicks: usize, map: MiniMap| {
        let mut h = Harness::with_built_in_art();
        h.ui.options.awareness.mini_map = map;
        h.frame(state);
        let minus = radar(&h).2[0];
        for _ in 0..clicks {
            click(&mut h, state, minus);
        }
        ring_at(&h)
    };
    let state = with_summon(outdoors(), 60.0);
    let own = pet(&state, 0, MiniMap::Off);
    assert_eq!(pet(&state, 4, MiniMap::Off), own);
    let below = GameState {
        in_dungeon: true,
        cell: Some(0xA9B4_0123),
        ..state
    };
    assert_eq!(pet(&below, 4, MiniMap::Outdoors), own);
}

/// `state` with the player's own summon `east` metres east of them.
fn with_summon(state: GameState, east: f32) -> GameState {
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    let summon = Blip {
        id: pyreal_primitives::ObjectId(8),
        dx: east,
        dy: 0.0,
        kind: BlipKind::Creature,
        colour: 0,
        shape: 0,
        name: "Tester's Wisp".into(),
    };
    GameState {
        targets: vec![summon.clone()],
        pets_near: [(summon.id, true)].into(),
        radar_pets: vec![summon],
        ..state
    }
}

/// The middle of the one ringed marker on the radar.
fn ring_at(h: &Harness) -> (f32, f32) {
    use pyreal_horizon::ui::awareness::OWN_GROUND;
    // Its ground is drawn a row at a time.
    let rows = h.list.quads.iter().filter(|q| q.colour == OWN_GROUND);
    let (lo, hi) = rows.fold(
        ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)),
        |(lo, hi), q| {
            let r = q.dst;
            (
                (lo.0.min(r.x), lo.1.min(r.y)),
                (hi.0.max(r.x + r.w), hi.1.max(r.y + r.h)),
            )
        },
    );
    assert!(lo.0 < hi.0, "the ring");
    ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0)
}

/// At each step out a marker stands where it is on the land, and a click on it selects it.
#[test]
fn markers_keep_their_place_and_their_click_at_the_widest_zooms() {
    use pyreal_client_contract::UiRequest;
    let east = 140.0;
    let state = with_summon(outdoors(), east);
    for (clicks, range) in [(2, 300.0), (3, 600.0), (4, 1200.0)] {
        let mut h = Harness::with_built_in_art();
        h.ui.options.awareness.mini_map = MiniMap::Outdoors;
        h.frame(&state);
        let (centre, radius, [minus, _]) = radar(&h);
        for _ in 0..clicks {
            click(&mut h, &state, minus);
        }
        let at = ring_at(&h);
        let want = (centre.0 + east / range * radius, centre.1);
        assert!(
            (at.0 - want.0).abs() < 1.0 && (at.1 - want.1).abs() < 1.0,
            "{range} m: {at:?}, not {want:?}"
        );
        h.move_to(at.0, at.1);
        h.frame(&state);
        h.press();
        let mut out = h.frame(&state);
        h.release();
        out.requests.extend(h.frame(&state).requests);
        assert!(
            out.requests
                .iter()
                .any(|q| matches!(q, UiRequest::Select(id) if id.0 == 8)),
            "{range} m"
        );
    }
}
