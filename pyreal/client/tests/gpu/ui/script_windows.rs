//! A RynthLua script's window on the desktop: the script, started from the scripts folder and
//! allowed nothing, draws its window with the game's own icons under the strip the host lays over
//! it; a click on its button reaches it, its list opens over it, and the strip's X takes it away.
//! Fixture: a headless `App` on the retail dats with the desktop's own plugin host, its settings
//! in a folder of the test's; the pointer is driven through the window's own events, and the
//! frame is read back from the device.

#![cfg(gpu)]

use std::time::{Duration, Instant};

use super::plugin_windows::{app_with, capture, click, px};
use crate::common::gpu_lock;

use pyreal_client::app::App;
use pyreal_client::plugins::{host_mut, DesktopPlugins};
use pyreal_plugin_host::scripts::{ScriptAsk, ScriptStrip};

const SCRIPT: &str = r#"
local views, ImGui = require("views"), require("imgui")
local h = views.Huds.CreateHud("Look")
h.Title = "Icons and a list"
h.DefaultSize = {300, 260}
h.Visible = true
local picked = 1
h.OnRender.Add(function()
  if ImGui.Button("Count") then print("pressed") end
  for _, id in ipairs({ 0x06000FDA, 0x06001F4D, 0x060010C4, 0x060032D2 }) do
    ImGui.Image(views.Huds.GetIconTexture(id).TexturePtr, {32, 32})
    ImGui.SameLine()
  end
  ImGui.NewLine()
  _, picked = ImGui.Combo("Kind", picked, {"sword", "bow", "wand"})
end)
"#;

const HUD_DEMO: &str =
    include_str!("../../../../../core/plugin-lua/src/rynthlua/examples/hud-demo.lua");

fn strips(app: &mut App) -> Vec<ScriptStrip> {
    host_mut(app).expect("the plugin host").script_strips()
}

fn frames(app: &mut App, n: usize) {
    for _ in 0..n {
        app.frame();
    }
}

/// Frames until `done`, for ten seconds at most: a window is drawn at its own rate by the clock,
/// and headless frames can be far quicker than that.
fn until(app: &mut App, done: impl Fn(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(app) && Instant::now() < end {
        app.frame();
    }
}

/// Save `code` as script `name` and start it, allowed nothing.
fn start(app: &mut App, name: &str, code: &str) {
    let ask = |app: &mut App, ask| {
        host_mut(app).expect("the plugin host").script_ask(ask);
        frames(app, 2);
    };
    let (saved, code) = (name.into(), code.into());
    ask(app, ScriptAsk::Save { name: saved, code });
    ask(app, ScriptAsk::Start(name.into()));
    until(app, |app| !strips(app).is_empty());
    frames(app, 30);
}

#[test]
fn a_scripts_window_is_drawn_under_its_strip_with_the_games_icons_and_closed_by_the_strips_x() {
    let _gpu = gpu_lock();
    let dir = std::env::temp_dir().join(format!("pyreal-script-window-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = DesktopPlugins {
        settings_dir: Some(dir.join("settings")),
        ..DesktopPlugins::default()
    };
    let mut app = app_with((800, 600), |app| plugins.install(app));
    let before = capture(&mut app, "script-window-before");

    start(&mut app, "look", SCRIPT);
    let console = |app: &mut App| -> Vec<String> {
        let host = host_mut(app).expect("the plugin host");
        let lines = host.script_console("look").expect("it runs").lines();
        lines.map(str::to_owned).collect()
    };
    let drawn = strips(&mut app);
    assert_eq!(drawn.len(), 1, "{:?}", console(&mut app));
    let strip = drawn[0].clone();
    assert_eq!(
        (strip.name.as_str(), strip.script.as_str()),
        ("Icons and a list", "look")
    );
    let shown = capture(&mut app, "script-window");
    let changed = |a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>), x: f32, y: f32| {
        let (a, b) = (px(a, x, y), px(b, x, y));
        a.0.abs_diff(b.0) > 8 || a.1.abs_diff(b.1) > 8 || a.2.abs_diff(b.2) > 8
    };
    let (x, y) = (strip.rect.x, strip.rect.y);
    assert!(changed(&before, &shown, x + 60.0, y + 5.0), "its strip");
    assert!(changed(&before, &shown, x + 60.0, y + 200.0), "its body");

    // Its button, then its list.
    click(&mut app, (x + 30.0, y + 22.0 + 20.0));
    until(&mut app, |app| console(app).iter().any(|l| l == "pressed"));
    frames(&mut app, 10);
    assert!(
        console(&mut app).iter().any(|l| l == "pressed"),
        "{:?}",
        console(&mut app)
    );
    click(&mut app, (x + 60.0, y + 22.0 + 82.0));
    frames(&mut app, 10);
    capture(&mut app, "script-window-list");

    let at = strip.close;
    click(&mut app, (at.x + at.w / 2.0, at.y + at.h / 2.0));
    frames(&mut app, 10);
    if !strips(&mut app).is_empty() {
        // The press that shut the list.
        click(&mut app, (at.x + at.w / 2.0, at.y + at.h / 2.0));
        frames(&mut app, 10);
    }
    assert!(strips(&mut app).is_empty(), "the X closes it");
    let closed = capture(&mut app, "script-window-closed");
    assert!(!changed(&before, &closed, x + 60.0, y + 200.0));

    // One of RynthLua's own examples, as it is.
    start(&mut app, "hud-demo", HUD_DEMO);
    assert_eq!(strips(&mut app)[0].name, "Tracker demo");
    capture(&mut app, "script-window-hud-demo");
    let _ = std::fs::remove_dir_all(&dir);
}
