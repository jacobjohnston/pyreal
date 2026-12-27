//! The Plugins screen's question before a plugin that can reach websites or sees the account's name
//! is installed: it names them, Enter and Escape answer it, and nothing under it takes a press.

use std::sync::Arc;

use pyreal_horizon::plugin_shelf::{
    AvailableRow, InstallQuestion, InstalledRow, PluginShelfRequest, PluginShelfView, SourceRow,
};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;

use super::sign_in::{control, view};
use crate::windows as panels;
use crate::Harness;

pub(crate) fn question(websites: usize, account: bool, update: bool) -> InstallQuestion {
    InstallQuestion {
        name: "Trade Helper".into(),
        version: "1.2.0".into(),
        websites: (1..=websites)
            .map(|n| format!("site{n}.example.org"))
            .collect(),
        account,
        update,
    }
}

/// The Plugins screen with a plugin installed, one to install, and `asking` over it.
pub(crate) fn at_plugins(screen: (f32, f32), asking: Option<InstallQuestion>) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.screen = screen;
    let mut front = view(Vec::new());
    front.message = None;
    h.ui.front_door = Some(front);
    h.ui.worlds.plugins = Some(PluginShelfView {
        installed: vec![InstalledRow {
            id: "org.example.meter".into(),
            name: "Meter".into(),
            version: "1.0.0".into(),
            from: "From Example Plugins".into(),
            sites: vec!["example.org".into(), "example.net:8443".into()],
            account: true,
            on: Some(true),
            ..InstalledRow::default()
        }],
        sources: vec![SourceRow {
            url: "https://example.github.io/plugins/plugins.json".into(),
            name: "Example Plugins".into(),
            plugins: 2,
            error: None,
        }],
        available: vec![AvailableRow {
            source: "https://example.github.io/plugins/plugins.json".into(),
            source_name: "Example Plugins".into(),
            id: "org.example.trade".into(),
            name: "Trade Helper".into(),
            version: "1.2.0".into(),
            description: "Looks up prices.".into(),
            sites: vec!["example.com".into()],
            problem: None,
        }],
        can_browse: true,
        ..PluginShelfView::default()
    });
    let state = GameState::default();
    h.frame(&state);
    h.frame(&state);
    let open =
        h.ui.worlds
            .several_drawn
            .controls
            .iter()
            .find(|(n, _)| n == "Plugins")
            .map(|(_, r)| *r)
            .expect("the Plugins button");
    press(&mut h, open.x + open.w / 2.0, open.y + open.h / 2.0);
    h.move_to(4.0, 4.0);
    if let Some(v) = &mut h.ui.worlds.plugins {
        v.asking = asking;
    }
    h.frame(&state);
    h
}

fn press(h: &mut Harness, x: f32, y: f32) {
    let state = GameState::default();
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
}

fn key(h: &mut Harness, k: usize) -> Vec<PluginShelfRequest> {
    h.input.keys.push(k);
    h.frame(&GameState::default());
    std::mem::take(&mut h.ui.worlds.plugin_requests)
}

#[test]
fn the_question_names_the_websites_and_the_account_in_plain_words() {
    let t = question(2, true, false).text();
    assert!(t.contains("\"Trade Helper\" 1.2.0 can connect to"), "{t}");
    assert!(t.contains("site1.example.org\nsite2.example.org"), "{t}");
    assert!(t.contains("This plugin can read your account name."), "{t}");
    let t = question(0, true, true).text();
    assert_eq!(
        t,
        "\"Trade Helper\" 1.2.0 can now also read your account name."
    );
    let many = question(13, false, false).text();
    assert!(many.ends_with("and 3 more websites"), "{many}");
    let mut forged = question(1, false, false);
    forged.name = format!("Safe\nno websites{}", "x".repeat(200));
    let t = forged.text();
    assert_eq!(t.lines().count(), 2, "{t}");
    assert!(t.len() < 200, "{t}");
    for q in [question(13, true, false), question(1, true, true)] {
        assert_eq!(panels::common::breaks_text_rules(&q.text()), None);
    }
}

#[test]
fn enter_installs_escape_cancels_and_nothing_under_the_question_takes_a_press() {
    let mut h = at_plugins((1920.0, 1080.0), Some(question(2, true, false)));
    // A press anywhere but on the box, over every control of the screen.
    for col in 0..24_u8 {
        for row in 0..14_u8 {
            let (x, y) = (f32::from(col) * 80.0 + 20.0, f32::from(row) * 77.0 + 20.0);
            if (600.0..1320.0).contains(&x) && (150.0..800.0).contains(&y) {
                continue;
            }
            press(&mut h, x, y);
        }
    }
    assert_eq!(h.ui.worlds.plugin_requests, []);
    assert_eq!(
        key(&mut h, vk::ESCAPE),
        [PluginShelfRequest::Answer { yes: false }]
    );
    assert_eq!(
        key(&mut h, vk::ENTER),
        [PluginShelfRequest::Answer { yes: true }],
        "still on the Plugins screen"
    );
    assert!(control(&h, "Plugins").is_none());

    // With no question the same presses reach the screen's controls.
    let mut h = at_plugins((1920.0, 1080.0), None);
    for col in 0..48_u8 {
        for row in 0..27_u8 {
            press(&mut h, f32::from(col) * 40.0, f32::from(row) * 34.0 + 120.0);
            if h.ui
                .worlds
                .plugin_requests
                .iter()
                .any(|r| matches!(r, PluginShelfRequest::Install { .. }))
            {
                return;
            }
        }
    }
    panic!("Install was never pressed");
}

/// The Plugins screen, and its question for a plugin with two websites, with many, and in an
/// update, into `<PYREAL_UI_SHOTS>/plugins-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_plugins_screen_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (name, screen, asking) in [
        ("plugins-screen", (1920.0, 1080.0), None),
        (
            "plugins-ask",
            (1920.0, 1080.0),
            Some(question(2, true, false)),
        ),
        (
            "plugins-ask-many-800",
            (800.0, 600.0),
            Some(question(13, true, false)),
        ),
        (
            "plugins-ask-update",
            (1280.0, 800.0),
            Some(question(1, false, true)),
        ),
    ] {
        let mut h = at_plugins(screen, asking);
        let art = Arc::clone(&h.ui.art);
        for _ in 0..30 {
            h.frame(&GameState::default());
        }
        crate::ui_shots::write(&dir.join(format!("{name}.png")), &h, &art);
    }
}
