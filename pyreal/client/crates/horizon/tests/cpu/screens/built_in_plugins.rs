//! RynthSuite on the Plugins screen: a built-in row over the installed plugins, there with none
//! installed, its tick the same switch as Enable RynthSuite, and nothing on it to update or remove.

use std::sync::Arc;

use pyreal_horizon::draw::Rect;
use pyreal_horizon::plugin_shelf::{InstalledRow, PluginShelfRequest, PluginShelfView, SourceRow};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::options::{tab, RYNTHSUITE_CAPTION};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use super::sign_in::view;
use crate::Harness;

/// The Plugins screen over `plugins`.
fn at_plugins(screen: (f32, f32), plugins: PluginShelfView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = screen;
    let mut front = view(Vec::new());
    front.message = None;
    h.ui.front_door = Some(front);
    h.ui.worlds.plugins = Some(plugins);
    h.ui.worlds.plugins_open = true;
    h.move_to(4.0, 4.0);
    h.frame(&GameState::default());
    h.frame(&GameState::default());
    h
}

fn drawn(h: &Harness, name: &str) -> Rect {
    h.ui.worlds
        .rynthsuite_drawn
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .expect("RynthSuite's row")
}

/// A click at `(x, y)`, its settings kept as the client keeps them; what it asked.
fn click(h: &mut Harness, (x, y): (f32, f32)) -> Vec<(String, String)> {
    let state = GameState::default();
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    let mut out: Vec<Outcome> = vec![h.frame(&state)];
    h.release();
    out.push(h.frame(&state));
    let asked: Vec<_> = out.into_iter().flat_map(|o| o.settings).collect();
    for (name, value) in &asked {
        assert_eq!(name, "rynthsuite");
        h.ui.options.rynthsuite = value == "true";
    }
    h.frame(&state);
    asked
}

fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn rynthsuite_is_listed_as_built_in_with_no_plugins_and_only_its_tick_takes_a_press() {
    let mut h = at_plugins((1920.0, 1080.0), PluginShelfView::default());
    assert_eq!(
        h.ui.worlds.rynthsuite_drawn.texts,
        ["RynthSuite", "Built-In"]
    );
    let (row, tick) = (drawn(&h, "row"), drawn(&h, "tick"));
    let mut x = tick.right() + 4.0;
    while x < row.right() {
        assert!(click(&mut h, (x, row.y + row.h / 2.0)).is_empty(), "{x}");
        x += 16.0;
    }
    assert_eq!(h.ui.worlds.plugin_requests, [], "no Update or Remove");
    assert_eq!(
        click(&mut h, middle(tick)),
        [("rynthsuite".to_owned(), "false".to_owned())]
    );
    assert_eq!(h.ui.worlds.plugin_requests, [], "no plugin's switch");
}

#[test]
fn the_plugins_tick_and_enable_rynthsuite_are_one_switch_before_any_login() {
    let state = GameState::default();
    let mut h = at_plugins((1920.0, 1080.0), PluginShelfView::default());
    h.ui.windows.options_page.tab = tab::INTERFACE;
    let tick = middle(drawn(&h, "tick"));
    for on in [false, true] {
        assert_eq!(click(&mut h, tick), [("rynthsuite".into(), on.to_string())]);
        assert_eq!(h.ui.windows.options_page.rynthsuite, on, "the option");
        assert_eq!(h.ui.windows.offers(WindowId::RynthAi), on);
    }
    // The option's own box, on the Settings window over the same screens.
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::INTERFACE;
    h.ui.windows.options_page.scroll[tab::INTERFACE] = f32::MAX;
    for _ in 0..30 {
        h.frame(&state);
    }
    let r =
        h.ui.windows
            .options_page
            .control(RYNTHSUITE_CAPTION)
            .expect("the box");
    for on in [false, true] {
        assert_eq!(
            click(&mut h, (r.x + 10.0, r.y + r.h / 2.0)),
            [("rynthsuite".into(), on.to_string())]
        );
        assert_eq!(h.ui.worlds.rynthsuite, on, "the Plugins row");
    }
}

/// Plugins installed keep their own rows, ticks and buttons under RynthSuite's.
#[test]
fn an_installed_plugin_keeps_its_own_tick_and_buttons_under_rynthsuite() {
    let mut h = at_plugins((1920.0, 1080.0), one_installed());
    let (row, tick) = (drawn(&h, "row"), drawn(&h, "tick"));
    let below = middle(tick).1 + 46.0;
    assert!(click(&mut h, (middle(tick).0, below)).is_empty());
    assert!(click(&mut h, (row.right() - 40.0, below)).is_empty());
    let id = || "org.example.meter".to_owned();
    assert_eq!(
        h.ui.worlds.plugin_requests,
        [
            PluginShelfRequest::SetOn {
                id: id(),
                on: false
            },
            PluginShelfRequest::Remove { id: id() }
        ]
    );
}

fn one_installed() -> PluginShelfView {
    PluginShelfView {
        installed: vec![InstalledRow {
            id: "org.example.meter".into(),
            name: "Meter".into(),
            version: "1.0.0".into(),
            from: "From Example Plugins".into(),
            on: Some(true),
            update: Some("1.1.0".into()),
            ..InstalledRow::default()
        }],
        sources: vec![SourceRow {
            url: "https://example.org/plugins.json".into(),
            name: "Example Plugins".into(),
            plugins: 1,
            error: None,
        }],
        can_browse: true,
        ..PluginShelfView::default()
    }
}

/// The Plugins screen with none and one installed, RynthSuite's tooltip, the Interface page and the
/// Character page with no character, into `<PYREAL_UI_SHOTS>/{plugins,interface,character}-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_rynthsuite_among_the_plugins_and_options_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = GameState::default();
    let settle = |h: &mut Harness| {
        for _ in 0..30 {
            h.frame(&state);
        }
    };
    let bare = || PluginShelfView {
        can_browse: true,
        ..PluginShelfView::default()
    };
    for (name, screen, plugins, hover) in [
        ("plugins-none", (1920.0, 1080.0), bare(), false),
        ("plugins-one-tip", (1920.0, 1080.0), one_installed(), true),
        ("plugins-one-800", (800.0, 600.0), one_installed(), false),
    ] {
        let mut h = at_plugins(screen, plugins);
        if hover {
            let row = middle(drawn(&h, "row"));
            h.move_to(row.0, row.1);
        }
        settle(&mut h);
        let art = Arc::clone(&h.ui.art);
        crate::ui_shots::write(&dir.join(format!("{name}.png")), &h, &art);
    }
    let mut h = at_plugins((1920.0, 1080.0), bare());
    h.ui.worlds.plugins_open = false;
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = tab::INTERFACE;
    settle(&mut h);
    let art = Arc::clone(&h.ui.art);
    crate::ui_shots::write(&dir.join("interface-top.png"), &h, &art);
    h.ui.windows.options_page.tab = tab::CHARACTER;
    settle(&mut h);
    crate::ui_shots::write(&dir.join("character-none.png"), &h, &art);
    h.ui.windows.options_page.tab = tab::INTERFACE;
    h.ui.windows.options_page.scroll[tab::INTERFACE] = f32::MAX;
    settle(&mut h);
    crate::ui_shots::write(&dir.join("interface-bottom.png"), &h, &art);
    let r =
        h.ui.windows
            .options_page
            .control(RYNTHSUITE_CAPTION)
            .expect("the box");
    h.move_to(r.x - 200.0, r.y + r.h / 2.0);
    settle(&mut h);
    crate::ui_shots::write(&dir.join("interface-bottom-tip.png"), &h, &art);
}
