//! The HUD Layout window: what it changes shows at once, Save keeps it, and Discard with changes
//! unsaved puts back the layout last kept. A layout is kept per world and character. In the
//! editor every element is a blank box with its name, whether or not it has anything to show.

use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::chat;
use pyreal_horizon::ui::game::{ChatWindow, GameState};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

fn in_world() -> GameState {
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    state.chat_windows = chat::WINDOWS
        .iter()
        .map(|id| ChatWindow {
            id: *id,
            filter: 0,
            title: None,
        })
        .collect();
    state
}

/// A click at `at`, and what it and the two frames after it asked for.
fn click_at(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Outcome {
    h.move_to(at.0, at.1);
    h.press();
    let mut out = h.frame(state);
    h.release();
    out.settings.extend(h.frame(state).settings);
    out.settings.extend(h.frame(state).settings);
    out
}

/// A drag with the left button from `from` to `to`, and what it asked for.
fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) -> Outcome {
    h.move_to(from.0, from.1);
    h.press();
    let mut out = h.frame(state);
    h.move_to(to.0, to.1);
    out.settings.extend(h.frame(state).settings);
    h.release();
    out.settings.extend(h.frame(state).settings);
    out
}

/// The interface in the world with its layout kept in `file`.
fn in_world_with(file: &std::path::Path, options: HorizonOptions, state: &GameState) -> Harness {
    let mut h = Harness::new(options);
    h.frame(state);
    h.ui.hud.layout = pyreal_horizon::ui::layout::HudLayout::load(file.to_owned());
    h.frame(state);
    h
}

fn open_layout(h: &mut Harness, state: &GameState) {
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(state);
}

fn minimap_middle(h: &Harness) -> (f32, f32) {
    let (_, r) =
        h.ui.hud
            .layout
            .outlines
            .iter()
            .find(|(n, _)| *n == "minimap")
            .cloned()
            .expect("the minimap's outline");
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A layout file in a fresh folder of its own.
fn layout_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-layout-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("horizon-hud-Tester.txt")
}

#[test]
fn moving_an_element_lights_save_and_only_save_keeps_it() {
    let state = in_world();
    let file = layout_file("save");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    open_layout(&mut h, &state);
    assert!(!h.ui.hud.layout_unsaved(), "nothing to save yet");
    let c = minimap_middle(&h);
    drag(&mut h, &state, c, (c.0 - 40.0, c.1 + 30.0));
    assert!(h.ui.hud.layout_unsaved(), "Save lights up");
    assert!(!file.exists(), "nothing is kept before Save");
    {
        let b = h.layout_button("Save");
        click_at(&mut h, &state, b)
    };
    let kept = std::fs::read_to_string(&file).expect("Save keeps the layout");
    assert_eq!(kept, "version 2\nminimap -40.0 30.0 1.00\n");
    assert!(!h.ui.hud.layout_unsaved(), "and goes dark");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn default_puts_every_element_back_and_leaves_the_editor_open_to_save_it() {
    let state = in_world();
    let file = layout_file("default");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "version 2\nminimap -40.0 30.0 1.00\n").unwrap();
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    open_layout(&mut h, &state);
    {
        let b = h.layout_button("Default");
        click_at(&mut h, &state, b)
    };
    assert!(
        h.ui.windows.is_open(WindowId::Layout),
        "the editor stays open"
    );
    assert!(h.ui.hud.layout.placements.is_empty(), "every element back");
    assert!(h.ui.hud.layout_unsaved(), "Save lights up");
    {
        let b = h.layout_button("Save");
        click_at(&mut h, &state, b)
    };
    let kept = std::fs::read_to_string(&file).expect("Save keeps the layout");
    assert_eq!(kept, "version 2\n");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn discarding_hud_layout_with_changes_unsaved_puts_back_the_layout_last_kept() {
    let state = in_world();
    let file = layout_file("close");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    open_layout(&mut h, &state);
    let c = minimap_middle(&h);
    drag(&mut h, &state, c, (c.0 - 40.0, c.1 + 30.0));
    {
        let b = h.layout_button("Save");
        click_at(&mut h, &state, b)
    };
    let c = minimap_middle(&h);
    drag(&mut h, &state, c, (c.0 - 100.0, c.1));
    assert!(h.ui.hud.layout_unsaved());
    {
        let b = h.layout_button("Discard");
        click_at(&mut h, &state, b)
    };
    assert!(!h.ui.windows.is_open(WindowId::Layout));
    let pl = h.ui.hud.layout.placements["minimap"];
    assert_eq!((pl.dx, pl.dy), (-40.0, 30.0), "back where it was saved");
    assert!(!h.ui.hud.layout_unsaved());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_chat_window_moved_in_hud_layout_is_kept_by_save_and_put_back_by_discard() {
    let state = in_world();
    let file = layout_file("chat");
    let mut options = HorizonOptions::default();
    let w = options.chat.move_to(2, None).expect("a window");
    options.chat.place_mut(w).at = Some((1300.0, 600.0));
    let mut h = in_world_with(&file, options, &state);
    h.frame(&state);
    let at = h.ui.hud.log.popped_at(w).unwrap();
    open_layout(&mut h, &state);
    let mid = (at.0 + 100.0, at.1 + 120.0);
    let out = drag(&mut h, &state, mid, (mid.0 + 50.0, mid.1 + 30.0));
    assert_eq!(h.ui.hud.log.popped_at(1), Some((at.0 + 50.0, at.1 + 30.0)));
    assert!(out.settings.is_empty(), "not kept on letting go");
    assert!(h.ui.hud.layout_unsaved(), "Save lights up");
    // Discard puts it back.
    {
        let b = h.layout_button("Discard");
        click_at(&mut h, &state, b)
    };
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(1), Some(at));
    // Moved again and saved, it is kept.
    open_layout(&mut h, &state);
    drag(&mut h, &state, mid, (mid.0 + 50.0, mid.1 + 30.0));
    let out = {
        let b = h.layout_button("Save");
        click_at(&mut h, &state, b)
    };
    assert!(out.settings.contains(&(
        "chat-window-1-at".to_owned(),
        format!("{},{}", at.0 + 50.0, at.1 + 30.0)
    )));
    assert!(!h.ui.hud.layout_unsaved());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// The bars' row counts `out` asked to keep.
fn rows_kept(out: &Outcome) -> Vec<(&str, &str)> {
    let all = out.settings.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    all.filter(|(k, _)| k.ends_with("-rows")).collect()
}

/// The shortcut bar slots on screen.
fn action_slots(h: &Harness) -> usize {
    h.ui.hud.drop_slots.len()
}

#[test]
fn action_bar_rows_show_at_once_are_kept_by_save_and_put_back_by_discard_and_default() {
    let state = in_world();
    let file = layout_file("action-rows");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    open_layout(&mut h, &state);
    assert_eq!(
        action_slots(&h),
        12,
        "one row until the player asks for more"
    );
    // The count names itself, and says what it does.
    let at = h.layout_plus("Action Bar Rows");
    h.move_to(at.0 - 200.0, at.1);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("its tooltip");
    assert_eq!(title, "Action Bar Rows");
    assert!(lines[0].contains("12 shortcuts"), "{lines:?}");
    // One more row shows at once, and is only kept by Save.
    let out = click_at(&mut h, &state, at);
    assert_eq!(action_slots(&h), 24);
    assert!(rows_kept(&out).is_empty(), "{:?}", out.settings);
    assert!(h.ui.hud.layout_unsaved());
    let discard = h.layout_button("Discard");
    click_at(&mut h, &state, discard);
    assert_eq!(action_slots(&h), 12, "put back by Discard");
    // Three is the most, whatever the spell bar has.
    open_layout(&mut h, &state);
    for _ in 0..4 {
        click_at(&mut h, &state, at);
    }
    assert_eq!(action_slots(&h), 36);
    let spells = h.layout_plus("Spell Bar Rows");
    click_at(&mut h, &state, spells);
    let save = h.layout_button("Save");
    h.move_to(save.0, save.1);
    h.press();
    let out = h.frame(&state);
    assert_eq!(rows_kept(&out), [("spell-rows", "2"), ("action-rows", "3")]);
    // The client takes the settings into the options before the next frame.
    (h.ui.options.spell_rows, h.ui.options.action_rows) = (2, 3);
    h.release();
    for _ in 0..3 {
        h.frame(&state);
        assert_eq!(action_slots(&h), 36);
    }
    assert!(!h.ui.hud.layout_unsaved());
    // Default asks for one row again, for Save to keep.
    let default = h.layout_button("Default");
    click_at(&mut h, &state, default);
    assert_eq!(action_slots(&h), 12);
    assert!(h.ui.hud.layout_unsaved());
}

/// HUD Layout's buttons take their presses with an element's box under them: over the bars at
/// their tallest, and where the player moved the window over the bars.
#[test]
fn hud_layout_s_buttons_work_over_an_element_s_box() {
    let mut state = in_world();
    state.combat_mode = pyreal_client_contract::combat_mode::MAGIC;
    for (spells, actions, moved) in [(5, 1, false), (4, 2, false), (1, 1, true)] {
        let what = format!("{spells} spell and {actions} action rows");
        let mut h = Harness::with_built_in_art();
        h.ui.options.scale = Some(1.25);
        (h.ui.options.spell_rows, h.ui.options.action_rows) = (spells, actions);
        h.frame(&state);
        open_layout(&mut h, &state);
        if moved {
            let mut at = h.ui.windows.state(WindowId::Layout);
            at.pos = Some((660.0, 700.0));
            h.ui.windows.set_state(WindowId::Layout, at);
            h.frame(&state);
        }
        let count = if spells < 5 {
            "Spell Bar Rows"
        } else {
            "Action Bar Rows"
        };
        let plus = h.layout_plus(count);
        click_at(&mut h, &state, plus);
        assert!(h.ui.hud.layout_unsaved(), "{what}: {count}");
        let save = h.layout_button("Save");
        let mut boxes = h.ui.hud.layout.outlines.iter();
        assert!(
            boxes.any(|(n, r)| n == "hotbars" && r.contains(save.0, save.1)),
            "{what}: the bars are under Save"
        );
        let out = click_at(&mut h, &state, save);
        assert_eq!(rows_kept(&out).len(), 1, "{what}: Save");
        assert!(h.ui.hud.layout.selected_placement().is_none(), "{what}");
    }
}

/// In the world at `host`, given port `port`, as Tester.
fn on_world(host: &str, port: u32) -> GameState {
    GameState {
        host: host.into(),
        address: pyreal_horizon::state::world_address(host, port),
        ..in_world()
    }
}

/// A fresh settings folder of its own.
fn settings_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pyreal-horizon-layouts-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The interface in the world as `state` says, keeping its settings in `dir`.
fn in_folder(dir: &std::path::Path, state: &GameState) -> Harness {
    let mut h = Harness::new(HorizonOptions::default());
    h.ui.hud.settings_dir = Some(dir.to_owned());
    h.frame(state);
    h
}

#[test]
fn two_worlds_on_one_host_keep_their_own_layouts_for_characters_of_one_name() {
    let dir = settings_folder("worlds");
    let one = on_world("retail.dereth.network", 19000);
    let two = on_world("retail.dereth.network", 29000);
    let mut h = in_folder(&dir, &one);
    open_layout(&mut h, &one);
    let c = minimap_middle(&h);
    drag(&mut h, &one, c, (c.0 - 40.0, c.1 + 30.0));
    {
        let b = h.layout_button("Save");
        click_at(&mut h, &one, b)
    };
    assert!(
        dir.join("horizon-hud-retail_dereth_network_19000-Tester.txt")
            .exists(),
        "kept by the world's host and port and the character's name"
    );
    let other = in_folder(&dir, &two);
    assert!(
        other.ui.hud.layout.placements.is_empty(),
        "the other world's Tester keeps the layout as it starts"
    );
    let again = in_folder(&dir, &one);
    let pl = again.ui.hud.layout.placements["minimap"];
    assert_eq!((pl.dx, pl.dy), (-40.0, 30.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_layout_kept_by_the_name_alone_is_carried_over_to_each_world_and_left_in_place() {
    use pyreal_horizon::ui::layout::file_name;
    let dir = settings_folder("carried");
    let earlier = dir.join("horizon-hud-Tester.txt");
    std::fs::write(&earlier, "minimap -40.0 30.0 1.00\n").unwrap();
    let one = on_world("retail.dereth.network", 19000);
    let h = in_folder(&dir, &one);
    let pl = h.ui.hud.layout.placements["minimap"];
    assert_eq!((pl.dx, pl.dy), (-40.0, 30.0));
    assert!(!h.ui.hud.layout_unsaved(), "nothing to save");
    let kept = dir.join(file_name(&one.address, "Tester"));
    assert_eq!(h.ui.hud.layout.file.as_deref(), Some(kept.as_path()));
    assert_eq!(
        std::fs::read_to_string(&kept).unwrap(),
        "version 2\nminimap -40.0 30.0 1.00\n",
        "kept by the world"
    );
    assert_eq!(
        std::fs::read_to_string(&earlier).unwrap(),
        "minimap -40.0 30.0 1.00\n",
        "and left in place"
    );
    // The other world on the host carries it over too; a world that has its own keeps it.
    let two = on_world("retail.dereth.network", 29000);
    assert!(in_folder(&dir, &two)
        .ui
        .hud
        .layout
        .placements
        .contains_key("minimap"));
    let three = on_world("retail.dereth.network", 39000);
    std::fs::write(
        dir.join(file_name(&three.address, "Tester")),
        "chat 5.0 5.0 1.00\n",
    )
    .unwrap();
    let own = in_folder(&dir, &three);
    assert_eq!(
        own.ui.hud.layout.placements.keys().collect::<Vec<_>>(),
        ["chat"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's HUD with one button, at the middle of the screen.
pub(super) fn plugin_hud(window: &str) -> pyreal_horizon::ui::plugins::PluginFrame {
    let button = pyreal_plugin_api::Value::map()
        .with("kind", "button")
        .with("id", "go")
        .with("text", "Go");
    plugin_hud_of(window, "center", vec![button])
}

/// A plugin's HUD at `anchor` holding `children`.
fn plugin_hud_of(
    window: &str,
    anchor: &str,
    children: Vec<pyreal_plugin_api::Value>,
) -> pyreal_horizon::ui::plugins::PluginFrame {
    use pyreal_plugin_api::{UiNode, Value};
    let tree = UiNode::window_from_value(
        &Value::map()
            .with("kind", "hud")
            .with("id", window)
            .with("anchor", anchor)
            .with("children", children),
    )
    .expect("a valid HUD");
    pyreal_horizon::ui::plugins::PluginFrame {
        views: vec![pyreal_plugin_ui::WindowView {
            tier: pyreal_plugin_ui::Tier::Plugin,
            plugin: "test.looter".into(),
            window: window.into(),
            tree: std::sync::Arc::new(tree),
            open: true,
            revision: 1,
            images: Vec::new(),
            size: None,
            by_player: true,
            minimized: false,
        }],
        ..Default::default()
    }
}

/// A plugin's HUD is an element of the HUD layout: outlined and named in the editor, moved by a
/// drag, kept by Save under its plugin and window, and once the editor is closed its button
/// answers where it was moved to.
#[test]
fn a_plugin_s_hud_is_moved_in_hud_layout_kept_by_save_and_answers_where_it_was_put() {
    let state = in_world();
    let file = layout_file("plugin");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    h.ui.windows.plugins.frame = plugin_hud("my hud");
    h.frame(&state);
    h.frame(&state);
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "my hud");
    assert_eq!(name, "plugin:test.looter/my%20hud", "one word for the file");
    assert_eq!(
        pyreal_horizon::ui::layout::element_title(&name),
        "test.looter: my hud"
    );
    let outline = |h: &Harness| {
        h.ui.hud
            .layout
            .outlines
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, r)| *r)
            .expect("the plugin's HUD is outlined")
    };
    let before = outline(&h);
    open_layout(&mut h, &state);
    let c = (before.x + before.w / 2.0, before.y + before.h / 2.0);
    drag(&mut h, &state, c, (c.0 + 200.0, c.1 + 100.0));
    {
        let b = h.layout_button("Save");
        click_at(&mut h, &state, b)
    };
    let kept = std::fs::read_to_string(&file).expect("Save keeps the layout");
    assert_eq!(kept, format!("version 2\n{name} 200.0 100.0 1.00\n"));
    {
        let b = h.layout_button("Discard");
        click_at(&mut h, &state, b)
    };
    assert!(!h.ui.windows.is_open(WindowId::Layout));
    h.frame(&state);
    let after = outline(&h);
    assert_eq!(
        (after.x - before.x, after.y - before.y),
        (200.0, 100.0),
        "drawn where it was put"
    );
    let go = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| after.contains(r.x + 1.0, r.y + 1.0))
        .expect("its button, a stop for the pad where the HUD now is");
    h.move_to(go.x + go.w / 2.0, go.y + go.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.plugins.take_inputs(),
        vec![pyreal_plugin_ui::Input::Click {
            plugin: "test.looter".into(),
            window: "my hud".into(),
            node: "go".into(),
        }],
        "its button answers where it was put"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// While the player has the HUDs unlocked, a plugin's HUD is outlined and a press on it moves it,
/// with no editor open: its place is kept in the character's layout file at once, and its button
/// takes no click; locked again, it stands where it was put and its button answers.
#[test]
fn unlocked_a_plugins_hud_is_moved_by_a_drag_and_kept_at_once() {
    let state = in_world();
    let file = layout_file("unlocked");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    let mut frame = plugin_hud("hud");
    frame.huds_unlocked = true;
    h.ui.windows.plugins.frame = frame;
    h.frame(&state);
    h.frame(&state);
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "hud");
    let outline = |h: &Harness| {
        h.ui.hud
            .layout
            .outlines
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, r)| *r)
            .expect("the plugin's HUD is drawn")
    };
    let before = outline(&h);
    let c = (before.x + before.w / 2.0, before.y + before.h / 2.0);
    drag(&mut h, &state, c, (c.0 - 150.0, c.1 + 60.0));
    assert!(
        h.ui.windows.plugins.take_inputs().is_empty(),
        "unlocked, its button takes no click"
    );
    let kept = std::fs::read_to_string(&file).expect("the place is kept at once");
    assert_eq!(kept, format!("version 2\n{name} -150.0 60.0 1.00\n"));
    let mut frame = plugin_hud("hud");
    frame.huds_unlocked = false;
    h.ui.windows.plugins.frame = frame;
    h.frame(&state);
    let after = outline(&h);
    assert_eq!(
        (after.x - before.x, after.y - before.y),
        (-150.0, 60.0),
        "drawn where it was put"
    );
    let go = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| after.contains(r.x + 1.0, r.y + 1.0))
        .expect("its button");
    h.move_to(go.x + go.w / 2.0, go.y + go.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.plugins.take_inputs(),
        vec![pyreal_plugin_ui::Input::Click {
            plugin: "test.looter".into(),
            window: "hud".into(),
            node: "go".into(),
        }],
        "locked, its button answers"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// The outline of element `name` in the editor this frame.
fn outline(h: &Harness, name: &str) -> Option<pyreal_horizon::draw::Rect> {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

/// With nothing selected, no fellowship, no effects and no waypoint, every element that shows only
/// when it has something to show still has its box in the editor, and Target Info is moved by it.
#[test]
fn an_element_with_nothing_to_show_has_its_box_in_the_editor_and_is_moved_by_it() {
    let state = in_world();
    let file = layout_file("empty");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    h.frame(&state);
    for name in ["target", "party", "status", "jump", "waypoint", "tracker"] {
        assert_eq!(outline(&h, name), None, "{name} is not drawn in play");
    }
    open_layout(&mut h, &state);
    h.frame(&state);
    for name in [
        "target", "party", "status", "jump", "waypoint", "tracker", "counts", "split", "ending",
    ] {
        assert!(
            outline(&h, name).is_some(),
            "{name} has a box in the editor"
        );
    }
    let r = outline(&h, "target").unwrap();
    let c = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    drag(&mut h, &state, c, (c.0 + 60.0, c.1 + 40.0));
    assert_eq!(h.ui.hud.layout.selected.as_deref(), Some("target"));
    let pl = h.ui.hud.layout.placements["target"];
    assert_eq!((pl.dx, pl.dy), (60.0, 40.0));
    let moved = outline(&h, "target").unwrap();
    assert_eq!((moved.x, moved.y), (r.x + 60.0, r.y + 40.0));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// In the editor what each element draws is hidden: its box is the only thing drawn inside it.
#[test]
fn in_the_editor_each_element_s_contents_are_hidden_behind_its_box() {
    let mut state = GameState::preview();
    state.in_world = true;
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Layout, 0.0);
    h.frame(&state);
    h.frame(&state);
    let outlines = h.ui.hud.layout.outlines.clone();
    assert!(outlines.len() > 10, "{outlines:?}");
    let quads = &h.list.quads;
    for (name, r) in &outlines {
        // The box's ground is the last quad over the whole outline; nothing under it is inside.
        let ground = quads
            .iter()
            .rposition(|q| q.dst == *r)
            .unwrap_or_else(|| panic!("{name}'s box"));
        let inside = |q: &pyreal_horizon::draw::Rect| {
            q.x >= r.x && q.y >= r.y && q.right() <= r.right() && q.bottom() <= r.bottom()
        };
        let under = quads[..ground].iter().filter(|q| inside(&q.dst)).count();
        assert_eq!(under, 0, "{name}: {under} quads of its own under its box");
    }
}

/// In the editor an element's name stays inside its box where it can: Effects Ending Soon's long
/// name in its short row, and every box of a usual size.
#[test]
fn in_the_editor_each_element_s_name_fits_inside_its_box() {
    let mut state = GameState::preview();
    state.in_world = true;
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Layout, 0.0);
    h.frame(&state);
    h.frame(&state);
    let outlines = h.ui.hud.layout.outlines.clone();
    let quads = &h.list.quads;
    let grounds: Vec<usize> = outlines
        .iter()
        .map(|(n, r)| {
            quads
                .iter()
                .rposition(|q| q.dst == *r)
                .unwrap_or_else(|| panic!("{n}'s box"))
        })
        .collect();
    let mut checked = Vec::new();
    for (i, (name, r)) in outlines.iter().enumerate() {
        let usual = r.w >= 100.0 && r.h >= 28.0;
        // Its box's quads: from its ground to the next box's.
        let Some(&next) = grounds.iter().filter(|g| **g > grounds[i]).min() else {
            continue;
        };
        if !usual && name != "ending" {
            continue;
        }
        for q in &quads[grounds[i]..next] {
            let d = q.dst;
            assert!(
                d.x >= r.x - 0.5
                    && d.y >= r.y - 0.5
                    && d.right() <= r.right() + 0.5
                    && d.bottom() <= r.bottom() + 0.5,
                "{name}'s name leaves its box {r:?}: {d:?}"
            );
        }
        checked.push(name.clone());
    }
    assert!(checked.iter().any(|n| n == "ending"), "{checked:?}");
}

/// While the HUDs are unlocked, the pointer over a plugin's HUD, and all through a drag of one, is
/// the interface's: the press that takes hold of it is not also the world's, where a left drag
/// turns the camera.
#[test]
fn unlocked_a_press_on_a_plugins_hud_is_not_the_worlds() {
    let state = in_world();
    let file = layout_file("unlocked-press");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    let mut frame = plugin_hud("hud");
    frame.huds_unlocked = true;
    h.ui.windows.plugins.frame = frame;
    h.frame(&state);
    h.frame(&state);
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "hud");
    let r = outline(&h, &name).expect("the plugin's HUD is drawn");
    // A corner of the HUD, off its button.
    let at = (r.x + 2.0, r.y + 2.0);
    h.move_to(at.0, at.1);
    h.frame(&state);
    assert!(h.ui.pointer_over_ui, "over an unlocked HUD");
    h.press();
    h.frame(&state);
    // Far off where the HUD was, while it is still held.
    h.move_to(at.0 - 300.0, at.1 + 200.0);
    h.frame(&state);
    assert!(h.ui.pointer_over_ui, "while a HUD is held");
    h.release();
    h.frame(&state);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Unlocked, a plugin's HUD standing over one of the game's own HUD elements, here the minimap, is
/// taken hold of and moved by a press on it there.
#[test]
fn unlocked_a_plugins_hud_over_the_minimap_is_moved_by_a_drag() {
    let state = in_world();
    let file = layout_file("unlocked-over-minimap");
    let mut h = in_world_with(&file, HorizonOptions::default(), &state);
    let canvas = pyreal_plugin_api::Value::map()
        .with("kind", "canvas")
        .with("id", "mini")
        .with("width", 200)
        .with("height", 200);
    let mut frame = plugin_hud_of("hud", "top_right", vec![canvas]);
    frame.huds_unlocked = true;
    h.ui.windows.plugins.frame = frame;
    h.frame(&state);
    h.frame(&state);
    let name = pyreal_horizon::ui::layout::plugin_hud("test.looter", "hud");
    let before = outline(&h, &name).expect("the plugin's HUD is drawn");
    let minimap = outline(&h, "minimap").expect("the minimap is drawn");
    let at = (before.x.max(minimap.x) + 4.0, before.y.max(minimap.y) + 4.0);
    assert!(before.contains(at.0, at.1) && minimap.contains(at.0, at.1));
    h.move_to(at.0, at.1);
    h.frame(&state);
    assert!(h.ui.pointer_over_ui);
    drag(&mut h, &state, at, (at.0 - 300.0, at.1 + 200.0));
    let after = outline(&h, &name).expect("the plugin's HUD is drawn");
    assert_eq!((after.x - before.x, after.y - before.y), (-300.0, 200.0));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
