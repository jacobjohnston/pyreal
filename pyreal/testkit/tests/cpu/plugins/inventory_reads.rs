//! The player's items as a plugin reads them: the host keeps one frame's list for all of that
//! frame's entries, and the next frame's list has what came since.

use pyreal_plugin_host::Package;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::claims::note_asserted;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

pyreal_testkit::scenarios! {
    scenario_a_plugins_item_list_is_the_frames_and_the_next_frame_has_what_came => a_plugins_item_list_is_the_frames_and_the_next_frame_has_what_came ["plugins.inventory.a-plugins-item-list-is-the-frames-and-the-next-frame-has-what-came"],
}

/// Two timers due together, each listing the names of the player's items.
const LOOKER: &str = r#"
local function look(tag)
	local names = {}
	for _, it in ipairs(game.inventory.items()) do
		table.insert(names, it.name or "gone")
	end
	table.sort(names)
	print(tag .. " " .. table.concat(names, ","))
end
task.every(500, function() look("a") end)
task.every(500, function() look("b") end)
"#;

fn held(id: u32, name: &str) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::FOOD,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    }
}

/// The last line each timer printed.
fn last(run: &PluginRun) -> (String, String) {
    let said = run.console("test.looker");
    let of = |tag: &str| {
        said.iter()
            .rev()
            .find(|l| l.starts_with(tag))
            .cloned()
            .unwrap_or_default()
    };
    (of("a "), of("b "))
}

fn a_plugins_item_list_is_the_frames_and_the_next_frame_has_what_came() {
    let manifest = "id = \"test.looker\"\nname = \"Looker\"\nversion = \"1.0.0\"\napi = \"0.7\"\n";
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "looker".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), LOOKER.as_bytes().to_vec()),
        ]
        .into(),
    });
    run.scripted_world("Tester", vec![held(0x8000_0201, "Apple")]);
    run.advance(1.0);
    assert_eq!(last(&run), ("a Apple".into(), "b Apple".into()));
    run.spawn(vec![held(0x8000_0202, "Pear")]);
    run.advance(1.0);
    assert_eq!(last(&run), ("a Apple,Pear".into(), "b Apple,Pear".into()));
    run.spawn(vec![held(0x8000_0203, "Bread")]);
    run.advance(1.0);
    assert_eq!(
        last(&run),
        ("a Apple,Bread,Pear".into(), "b Apple,Bread,Pear".into()),
        "{:#?}",
        run.console("test.looker")
    );
    note_asserted(
        "plugins.inventory.a-plugins-item-list-is-the-frames-and-the-next-frame-has-what-came",
    );
}
