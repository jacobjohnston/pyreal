//! Each entry of the menu bar's menus draws its icon left of its name, at every interface scale.

use pyreal_horizon::draw::{Quad, Rect};
use pyreal_horizon::ui::game::GameState;

use crate::Harness;

/// An administrator on DreamWeave, so the Character menu lists DreamWeave and System lists Admin.
fn dreamweave_admin() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        is_admin: true,
        name: "Tester".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        ..GameState::default()
    }
}

/// The interface at scale `k` on a window that offers it, with `button`'s menu open and the
/// pointer off it.
fn open_at(k: f32, button: &str, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.server_interfaces = true;
    h.ui.options.scale = Some(k);
    h.screen = (1920.0 * k, 1080.0 * k);
    h.frame(state);
    let bar_y = h.screen.1 - 38.0 * k;
    let mut x = h.screen.0 - 600.0 * k;
    while x < h.screen.0 {
        h.move_to(x, bar_y);
        h.frame(state);
        h.frame(state);
        if h.ui
            .hud
            .shown_tip()
            .is_some_and(|(t, _)| t == button || t.starts_with(&format!("{button} (")))
        {
            break;
        }
        x += 4.0;
    }
    assert!(x < h.screen.0, "no {button} button on the bar at {k}");
    h.move_to(x + 4.0 * k, bar_y);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.move_to(10.0, 10.0);
    h.frame(state);
    h.frame(state);
    h
}

/// Where each of `icons` is drawn as a sub-menu entry's icon, in order.
fn icon_places(h: &Harness, k: f32, icons: &[&str]) -> Vec<Quad> {
    let side = (20.0 * k).round();
    icons
        .iter()
        .map(|name| {
            let s = h.ui.art.piece(name, k).expect("a built-in icon");
            let drawn: Vec<&Quad> = h
                .list
                .quads
                .iter()
                .filter(|q| q.tex == Some(s.tex) && q.src == s.src && q.dst.w == side)
                .collect();
            assert_eq!(drawn.len(), 1, "{name} at {k}");
            *drawn[0]
        })
        .collect()
}

/// Every quad of another picture (the names' letters) on the icon's line starts right of it.
fn left_of_name(h: &Harness, icon: &Quad) -> bool {
    let band = Rect::new(0.0, icon.dst.y, f32::MAX, icon.dst.h);
    let on_line: Vec<&Quad> = h
        .list
        .quads
        .iter()
        .filter(|q| q.tex.is_some() && q.tex != icon.tex)
        .filter(|q| {
            let mid = q.dst.y + q.dst.h / 2.0;
            mid > band.y && mid < band.y + band.h && q.dst.x >= icon.dst.x - 1.0
        })
        .collect();
    !on_line.is_empty() && on_line.iter().all(|q| q.dst.x >= icon.dst.right())
}

#[test]
fn every_sub_menu_entry_draws_its_icon_left_of_its_name_at_every_scale() {
    let state = dreamweave_admin();
    let menus: [(&str, &[&str]); 3] = [
        (
            "Character",
            &[
                "menu.character",
                "menu.inventory",
                "icon.rynth",
                "icon.globe",
            ],
        ),
        ("Travel", &["menu.map", "icon.house"]),
        (
            "System",
            &[
                "icon.crown",
                "menu.settings",
                "icon.layout",
                "icon.beetle",
                "menu.logout",
                "icon.power",
            ],
        ),
    ];
    for k in [1.0, 1.5, 2.0] {
        for (button, icons) in menus {
            let h = open_at(k, button, &state);
            assert_eq!(h.ui.hud.shown_menu().len(), icons.len(), "{button} at {k}");
            let places = icon_places(&h, k, icons);
            for pair in places.windows(2) {
                assert_eq!(pair[0].dst.x, pair[1].dst.x, "{button} at {k}: one column");
                assert!(pair[0].dst.y < pair[1].dst.y, "{button} at {k}: in order");
            }
            for (icon, name) in places.iter().zip(icons.iter()) {
                assert!(left_of_name(&h, icon), "{name} at {k}");
            }
        }
    }
}

#[test]
fn dreamweave_s_entry_and_icon_stay_off_with_server_specific_interfaces_off() {
    let state = dreamweave_admin();
    let mut h = open_at(1.0, "Character", &state);
    assert!(h.ui.hud.shown_menu().iter().any(|(l, _)| l == "DreamWeave"));
    h.ui.options.server_interfaces = false;
    h.frame(&state);
    h.frame(&state);
    let rows: Vec<&str> =
        h.ui.hud
            .shown_menu()
            .iter()
            .map(|(l, _)| l.as_str())
            .collect();
    assert_eq!(rows, ["Character", "Inventory", "RynthSuite"]);
    let globe = h.ui.art.piece("icon.globe", 1.0).expect("the globe");
    assert!(!h
        .list
        .quads
        .iter()
        .any(|q| q.tex == Some(globe.tex) && q.src == globe.src));
}
