//! `nav.move_along` from a plugin's own code: each place reached told to it in turn, and `nav.stop`
//! from a point's handler ending the movement there.

use pyreal_plugin_host::Package;
use pyreal_testkit::claims::note_asserted;
use pyreal_testkit::plugins::{PluginRun, START_NS};

pyreal_testkit::scenarios! {
    scenario_a_move_along_reaches_each_place_in_turn_and_stops_when_told => a_move_along_reaches_each_place_in_turn_and_stops_when_told ["plugins.nav.a-move-along-reaches-each-place-in-turn-and-stops-when-told"],
}

/// Walks east through two places (`/go`), or stops on reaching the first (`/cut`).
const WALKER: &str = r#"
local function go(cut)
	task.spawn(function()
		local ok, r = pawait(nav.move_along({ { ns = 42.2, ew = 33.83 }, { ns = 42.2, ew = 33.86 } }, {
			range = 2,
			on_point = function(i, place)
				print("reached " .. i .. " " .. place.ew)
				if cut then
					nav.stop()
				end
			end,
		}))
		if ok then
			print("done " .. r.points)
		else
			print("failed " .. tostring(r))
		end
	end)
end
commands.add("go", "", function() go(false) end)
commands.add("cut", "", function() go(true) end)
"#;

fn walker() -> PluginRun {
    let manifest = "id = \"test.walker\"\nname = \"Walker\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"act.interactive\" = \"Walks.\"\n\
         [capabilities]\nrequired = [\"nav.moveto\"]\n";
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "walker".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.as_bytes().to_vec()),
            ("main.lua".to_owned(), WALKER.as_bytes().to_vec()),
        ]
        .into(),
    });
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    run
}

fn a_move_along_reaches_each_place_in_turn_and_stops_when_told() {
    let mut run = walker();
    run.type_line("/go");
    run.advance(12.0);
    let said = run.console("test.walker");
    assert_eq!(
        said,
        ["reached 1 33.83", "reached 2 33.86", "done 2"],
        "{said:#?}"
    );
    let (ns, ew, _) = run.player_place().expect("placed");
    assert!(
        (ns - START_NS).abs() < 0.01 && (ew - 33.86).abs() < 0.01,
        "{ns} {ew}"
    );

    let mut run = walker();
    run.type_line("/cut");
    run.advance(12.0);
    let said = run.console("test.walker");
    assert_eq!(said, ["reached 1 33.83", "failed stopped"], "{said:#?}");
    note_asserted("plugins.nav.a-move-along-reaches-each-place-in-turn-and-stops-when-told");
}
