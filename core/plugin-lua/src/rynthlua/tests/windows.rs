//! A script's windows: what is drawn, what the player's hand does, and how errors end.

use pyreal_plugin_api::Value;

use super::host::{Host, Script};

/// A script whose one hud, shown, draws `body`.
fn hud(body: &str) -> Script {
    let mut s = Script::in_world(&format!(
        "views = require('views') hud = views.Huds.CreateHud('H') hud.Visible = true\n\
         hud.OnRender.Add(function()\n{body}\nend)"
    ));
    s.run(4, 100);
    s
}

fn input(s: &mut Script, window: i64, kind: &str, x: f64, y: f64) {
    let e = Value::map()
        .with("window", window)
        .with("kind", kind)
        .with("x", x)
        .with("y", y)
        .with("button", "left");
    s.send("ui.immediate.input", e);
}

/// Move there, press and let go, as the host tells it.
fn click(s: &mut Script, window: i64, x: f64, y: f64) {
    input(s, window, "move", x, y);
    s.send(
        "ui.immediate.input",
        Value::map().with("window", window).with("kind", "focus"),
    );
    input(s, window, "down", x, y);
    input(s, window, "up", x, y);
}

fn key(s: &mut Script, key: &str) {
    let e = Value::map().with("window", 1_i64).with("kind", "key");
    s.send("ui.immediate.input", e.with("key", key).with("down", true));
}

fn text(s: &mut Script, text: &str) {
    let e = Value::map().with("window", 1_i64).with("kind", "text");
    s.send("ui.immediate.input", e.with("text", text));
}

fn windows(s: &Script) -> Vec<Value> {
    let Some((frame, _)) = &s.host.frame else {
        return Vec::new();
    };
    frame.get("windows").as_list().unwrap_or_default().to_vec()
}

fn ids(s: &Script) -> Vec<i64> {
    let all = windows(s);
    all.iter().filter_map(|w| w.get("id").as_i64()).collect()
}

fn rect(s: &Script) -> Vec<f64> {
    let r = windows(s)[0].get("rect").clone();
    let r = r.as_list().unwrap_or_default().to_vec();
    r.iter().filter_map(Value::as_f64).collect()
}

/// The first widget's top left is 8 inside the window, under the host's title strip.
const LEFT: f64 = 60.0 + 8.0;
const TOP: f64 = 60.0 + 22.0 + 8.0;

#[test]
fn a_hud_is_listed_then_drawn_under_the_hosts_strip() {
    let s = hud("ImGui.Text('hello')");
    assert_eq!(s.host.huds.len(), 1);
    let h = &s.host.huds[0];
    assert_eq!(h.get("id").as_i64(), Some(1));
    assert_eq!(h.get("name").as_str(), Some("H"));
    assert_eq!(h.get("shown").as_bool(), Some(true));
    assert_eq!(ids(&s), [1]);
    // Every vertex is below the strip, which the host paints.
    let (_, bytes) = s.host.frame.as_ref().expect("a frame");
    let lists = windows(&s)[0].get("lists").clone();
    let len = lists.as_list().unwrap()[0]
        .get("vertices")
        .get("len")
        .as_i64();
    let vertices = &bytes[..usize::try_from(len.unwrap()).unwrap()];
    assert!(vertices.len() > 20 * 4 * 5);
    for v in vertices.as_chunks::<20>().0 {
        let y = f32::from_le_bytes([v[4], v[5], v[6], v[7]]);
        assert!(y >= 82.0, "{y}");
    }
    assert!(s.host.textures.contains_key(&1));
}

#[test]
fn a_click_is_answered_once() {
    let mut s = hud(
        "if ImGui.Button('Go', {60, 24}) then print('clicked') end\n\
         local c c, box = ImGui.Checkbox('Box', box) if c then print('box', box) end",
    );
    click(&mut s, 1, LEFT + 10.0, TOP + 10.0);
    s.run(4, 100);
    assert_eq!(s.said(), ["clicked"]);
    click(&mut s, 1, LEFT + 10.0, TOP + 38.0);
    s.run(4, 100);
    // Let go elsewhere, a press is no click.
    input(&mut s, 1, "move", LEFT + 10.0, TOP + 10.0);
    input(&mut s, 1, "down", LEFT + 10.0, TOP + 10.0);
    input(&mut s, 1, "up", LEFT + 200.0, TOP + 100.0);
    s.run(4, 100);
    assert_eq!(s.said(), ["clicked", "box\ttrue"]);
}

#[test]
fn a_slider_follows_the_pointer_and_a_field_what_is_typed() {
    let mut s = hud(
        "local c c, n = ImGui.SliderInt('N', n or 0, 0, 100) if c then print('n', n) end\n\
         c, t = ImGui.InputText('T', t or 'ab', 8) if c then print('t', t) end\n\
         c, k = ImGui.InputInt('K', k or 5) if c then print('k', k) end",
    );
    input(&mut s, 1, "move", LEFT + 10.0, TOP + 10.0);
    input(&mut s, 1, "down", LEFT + 1.0, TOP + 10.0);
    input(&mut s, 1, "move", LEFT + 900.0, TOP + 10.0);
    input(&mut s, 1, "up", LEFT + 900.0, TOP + 10.0);
    s.run(4, 100);
    assert_eq!(s.said(), ["n\t100"]);
    click(&mut s, 1, LEFT + 100.0, TOP + 38.0);
    s.run(2, 100);
    text(&mut s, "cé");
    s.run(2, 100);
    key(&mut s, "backspace");
    s.run(2, 100);
    text(&mut s, "0123456789");
    s.run(2, 100);
    key(&mut s, "escape");
    s.run(2, 100);
    assert_eq!(s.said()[1..], ["t\tabcé", "t\tabc", "t\tabc01234", "t\tab"]);
    // The two buttons after a number's field.
    let end = LEFT + (320.0 * 0.65_f64).floor();
    click(&mut s, 1, end - 5.0, TOP + 66.0);
    s.run(4, 100);
    assert_eq!(s.said().last(), Some(&"k\t6"));
}

#[test]
fn a_combo_opens_a_window_of_its_own() {
    let mut s = hud(
        "local c c, i = ImGui.Combo('C', i or 0, { 'one', 'two', 'three' }) if c then print(i) end",
    );
    click(&mut s, 1, LEFT + 20.0, TOP + 10.0);
    s.run(3, 100);
    assert_eq!(ids(&s), [1, 1001]);
    click(&mut s, 1001, LEFT + 20.0, TOP + 24.0 + 22.0 + 10.0);
    s.run(3, 100);
    assert_eq!(s.said(), ["1"]);
    assert_eq!(ids(&s), [1]);
}

#[test]
fn a_tooltip_waits_for_the_pointer_to_rest() {
    let mut s = hud("ImGui.Text('hello there') ImGui.SetItemTooltip('more')");
    input(&mut s, 1, "move", LEFT + 10.0, TOP + 5.0);
    s.run(1, 50);
    assert_eq!(ids(&s), [1]);
    s.run(4, 200);
    assert_eq!(ids(&s), [1, 1002]);
    input(&mut s, 1, "left", 0.0, 0.0);
    s.run(2, 100);
    assert_eq!(ids(&s), [1]);
}

/// Twenty errors in a row stop a hud, its last good frame under the error, until it is hidden and
/// shown again.
#[test]
fn a_hud_that_keeps_failing_stops_until_shown_again() {
    let mut s = hud("passes = (passes or 0) + 1 ImGui.Text('fine') if bad then nothing.x = 1 end");
    let good = s.host.frame.clone().expect("a frame");
    s.send(
        "rynth.exec",
        Value::map().with("code", "bad = true passes = 0"),
    );
    s.run(100, 100);
    let error = s.host.huds[0].get("error").as_str().map(str::to_owned);
    let error = error.expect("an error");
    assert!(
        error.starts_with("test.lua:3: ") && error.contains("nil"),
        "{error}"
    );
    // The error is drawn over the good frame.
    let now = s.host.frame.clone().expect("a frame");
    assert!(now.1.len() > good.1.len());
    let told = s
        .said()
        .iter()
        .filter(|l| l.contains("stopped drawing after 20 errors"))
        .count();
    assert_eq!(told, 1, "{:?}", s.said());
    s.send(
        "rynth.exec",
        Value::map().with("code", "print(passes) bad = false"),
    );
    s.run(20, 100);
    assert_eq!(s.said().last(), Some(&"20"));
    s.send(
        "rynth.exec",
        Value::map().with("code", "hud.Visible = false hud.Visible = true"),
    );
    s.run(5, 100);
    assert_eq!(s.host.huds[0].get("error"), &Value::Nil);
    assert_eq!(
        s.host.frame.as_ref().expect("a frame").1.len(),
        good.1.len()
    );
}

#[test]
fn what_a_pass_may_not_do() {
    for (body, want) in [
        (
            "sleep(10)",
            "sleep/await can't be used in OnRender; use spawn",
        ),
        (
            "for i = 1, 1600 do ImGui.Text('x') end",
            "hud H drew more than 1500 items",
        ),
        (
            "ImGui.PopID()",
            "ImGui.PopID() without a PushID() in this block",
        ),
        (
            "ImGui.EndChild()",
            "ImGui.EndChild() without a matching BeginChild()",
        ),
        (
            "ImGui.Nope()",
            "ImGui.Nope isn't supported by RynthLua windows yet",
        ),
        (
            "ImGui.Dummy(5)",
            "ImGui.Dummy: size must be a Vector2 or {x, y}, not number",
        ),
    ] {
        let mut s = hud(body);
        s.run(60, 100);
        let error = s.host.huds[0]
            .get("error")
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(error.ends_with(want), "{body}: {error}");
    }
    let s = Script::in_world("print(pcall(ImGui.Text, 'x'))");
    let mut s = s;
    s.run(1, 10);
    assert_eq!(
        s.said(),
        ["false\tImGui.Text: ImGui calls only work inside a hud's OnRender"]
    );
}

/// A pass that never ends is given up, and holds up neither the script nor its other huds.
#[test]
fn an_endless_pass_is_given_up() {
    let mut s = hud("if endless then while true do end end ImGui.Text('x')");
    s.send(
        "rynth.exec",
        Value::map().with(
            "code",
            "endless = true for i = 1, 3 do sleep(100) print(i) end",
        ),
    );
    s.run(80, 100);
    let said = s.said();
    assert!(said.contains(&"3"), "{said:?}");
    assert!(
        said.iter().any(|l| l.contains("OnRender ran too long")),
        "{said:?}"
    );
    assert_eq!(s.host.ended, None);
}

/// The host's X, and what the player last chose is how the hud starts next time.
#[test]
fn the_players_choice_is_kept() {
    let mut s = hud("ImGui.Text('x')");
    s.send(
        "rynth.exec",
        Value::map().with("code", "hud.OnHide.Add(function() print('hidden') end)"),
    );
    s.run(1, 10);
    let told = |show: bool| Value::map().with("id", 1_i64).with("show", show);
    s.send("rynth.hud", told(false));
    assert_eq!(s.host.huds[0].get("shown").as_bool(), Some(false));
    s.run(2, 100);
    assert_eq!(s.said(), ["hidden"]);
    assert!(ids(&s).is_empty());
    s.send("rynth.hud", told(true));
    s.run(3, 100);
    assert_eq!(ids(&s), [1]);
    let mut host = Host::in_world();
    host.store = std::mem::take(&mut s.host.store);
    let mut s = Script::on(
        host,
        "local v = require('views').Huds print(v.CreateHud('H').Visible, v.CreateHud('Other').Visible)",
    );
    s.run(2, 100);
    assert_eq!(s.said(), ["true\tfalse"]);
}

#[test]
fn a_window_is_moved_sized_and_folded_by_its_frame() {
    let mut s = hud("ImGui.Text('x')");
    assert_eq!(rect(&s), [60.0, 60.0, 320.0, 240.0]);
    input(&mut s, 1, "down", 100.0, 70.0);
    input(&mut s, 1, "move", 150.0, 100.0);
    input(&mut s, 1, "up", 150.0, 100.0);
    s.run(1, 500);
    assert_eq!(rect(&s), [110.0, 90.0, 320.0, 240.0]);
    input(&mut s, 1, "down", 428.0, 328.0);
    input(&mut s, 1, "move", 478.0, 348.0);
    input(&mut s, 1, "up", 478.0, 348.0);
    s.run(1, 500);
    assert_eq!(rect(&s), [110.0, 90.0, 370.0, 260.0]);
    for _ in 0..2 {
        input(&mut s, 1, "down", 150.0, 100.0);
        input(&mut s, 1, "up", 150.0, 100.0);
    }
    s.run(1, 500);
    assert_eq!(rect(&s), [110.0, 90.0, 370.0, 22.0]);
    let mut host = Host::in_world();
    host.store = std::mem::take(&mut s.host.store);
    let mut s = Script::on(
        host,
        "h = require('views').Huds.CreateHud('H') h.Visible = true h.OnRender.Add(function() end)",
    );
    s.run(3, 100);
    assert_eq!(rect(&s), [110.0, 90.0, 370.0, 22.0]);
}

/// Without a title bar the whole of the window is the script's, and the host is told so.
#[test]
fn a_frameless_hud_leaves_no_strip() {
    let mut s = hud("ImGui.Button('Go', {60, 24}) if hits then return end");
    s.send(
        "rynth.exec",
        Value::map().with("code", "hud.WindowSettings = ImGuiWindowFlags.NoTitleBar"),
    );
    s.run(4, 100);
    assert_eq!(s.host.huds[0].get("frameless").as_bool(), Some(true));
    assert_eq!(rect(&s), [60.0, 60.0, 320.0, 240.0]);
    let (_, bytes) = s.host.frame.as_ref().expect("a frame");
    let y = f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    assert!((y - 60.0).abs() < 0.01, "{y}");
}

/// Nothing is sent while nothing shown changes.
#[test]
fn a_still_window_is_not_sent_again() {
    let mut s = hud("ImGui.Text('still')");
    s.host.frame = None;
    s.run(30, 100);
    assert!(s.host.frame.is_none());
}

/// A game's picture is drawn with a texture of its own, whichever call draws it.
#[test]
fn a_picture_of_the_games_is_drawn() {
    let s = hud(
        "ImGui.Image(views.Huds.GetIconTexture(0x06001234).TexturePtr, {24, 24}) \
         ImGui.Image(0x06001235, Vector2(16, 16), Vector2(0, 0), Vector2(1, 1), Vector4(1, 0, 0, 1), 0xFF00FF00) \
         ImGui.ImageButton('b', views.Huds.GetSpellIconTexture(1), {32, 32})",
    );
    let shown = windows(&s);
    let mut pictures = std::collections::BTreeSet::new();
    for list in shown[0].get("lists").as_list().unwrap() {
        for c in list.get("commands").as_list().unwrap() {
            pictures.insert(c.get("texture").as_i64().unwrap());
        }
    }
    assert_eq!(
        pictures.len(),
        4,
        "the letters' page and three: {pictures:?}"
    );
}
