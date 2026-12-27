//! Crafting for plugins: what the character's items make, asked of a world that answers it, and
//! the server's craft question about a plugin's own combine, answered by that plugin alone.

use pyreal_plugin_host::Package;
use pyreal_protocol::admin::{RecipeAnswerStatus, RecipeMatch};
use pyreal_rules::weenie::item_type;
use pyreal_testkit::claims::note_asserted;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};

pyreal_testkit::scenarios! {
    scenario_a_plugin_asks_the_world_what_its_items_make_once_a_second_at_most => a_plugin_asks_the_world_what_its_items_make_once_a_second_at_most ["plugins.actions.a-plugin-asks-the-world-what-its-items-make-once-a-second-at-most"],
    scenario_a_craft_question_about_a_plugins_own_combine_is_its_alone_to_answer => a_craft_question_about_a_plugins_own_combine_is_its_alone_to_answer ["plugins.actions.a-craft-question-about-a-plugins-own-combine-is-its-alone-to-answer"],
}

const HEADS: u32 = 0x8000_0F01;
const SHAFTS: u32 = 0x8000_0F02;

/// A plugin that asks what items make (`/ask <ids>`), combines two (`/combine <a> <b>`) and
/// answers its craft questions as told (`/answer yes|no|wait`), printing what it hears.
const CRAFTER: &str = r#"
local answer = nil
commands.add("ask", "", function(args)
	local ids = {}
	for w in string.gmatch(args or "", "%S+") do
		table.insert(ids, tonumber(w))
	end
	task.spawn(function()
		local ok, v = pcall(function()
			return craft.recipes(ids)
		end)
		if not ok then
			print("refused " .. tostring(v))
			return
		end
		local done, r = pawait(v)
		if not done then
			print("failed " .. tostring(r))
			return
		end
		for _, m in ipairs(r) do
			print(string.format("makes %s x%d from %d on %d at %.2f lost %s %s", m.makes.name,
				m.makes.count, m.item, m.target, m.chance, tostring(m.fails.item_lost),
				tostring(m.fails.target_lost)))
		end
		print("answered " .. #r)
	end)
end)
commands.add("combine", "", function(args)
	local a, b = string.match(args, "(%S+) (%S+)")
	task.spawn(function()
		pawait(act.use_on(tonumber(a), tonumber(b)))
	end)
end)
commands.add("answer", "", function(args)
	if args == "yes" then
		answer = true
	elseif args == "no" then
		answer = false
	else
		answer = nil
	end
end)
on("craft.confirm", function(e)
	print(string.format("asked %d %d on %d at %.2f", e.question, e.item, e.target, e.chance or -1))
	if answer ~= nil then
		task.spawn(function()
			local ok, why = pawait(act.confirm(e.question, answer))
			print("confirmed " .. tostring(ok) .. " " .. tostring(why))
		end)
	end
end)
"#;

/// Another plugin, which answers a question it was not told (`/guess <question>`) and prints any
/// it hears.
const OTHER_PLUGIN: &str = r#"
commands.add("guess", "", function(args)
	task.spawn(function()
		local ok, why = pawait(act.confirm(tonumber(args), true))
		print("guessed " .. tostring(ok) .. " " .. tostring(why))
	end)
end)
on("craft.confirm", function(e)
	print("asked " .. e.question)
end)
"#;

fn package(id: &str, main: &str) -> Package {
    let manifest = format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\
         [permissions]\n\"auto.craft\" = \"Crafts.\"\n\"act.interactive\" = \"Commands.\"\n\
         [capabilities]\noptional = [\"craft.recipes\"]\n"
    );
    Package {
        origin: id.into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    }
}

/// Something in the pack used on something else there.
fn item(id: u32, name: &str) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MISC,
        container: Some(SCRIPTED_PLAYER),
        stack: Some(1),
        useability: Some(0x08 | (0x08 << 16)),
        target_type: Some(item_type::MISC),
        ..ScriptedObject::default()
    }
}

/// A scripted world that allows automation, holding a bundle of heads and one of shafts, with
/// `plugins` loaded.
fn world(plugins: &[(&str, &str)]) -> PluginRun {
    let mut run = PluginRun::new();
    run.host().set_world_policy(
        pyreal_plugin_host::policy_doc::parse(
            "policy_version = 1\n[automation]\ndefault = \"allow\"\n",
        )
        .expect("a policy"),
    );
    for (id, main) in plugins {
        run.load(package(id, main));
    }
    run.scripted_world(
        "Tester",
        vec![
            item(HEADS, "Bundle of Deadly Arrowheads"),
            item(SHAFTS, "Bundle of Arrowshafts"),
        ],
    );
    run.advance(0.5);
    run
}

fn said(run: &PluginRun, plugin: &str, line: &str) -> bool {
    run.console(plugin).iter().any(|l| l.contains(line))
}

/// Behaviour: plugins.actions.a-plugin-asks-the-world-what-its-items-make-once-a-second-at-most
fn a_plugin_asks_the_world_what_its_items_make_once_a_second_at_most() {
    const P: &str = "test.crafter";
    let mut run = world(&[(P, CRAFTER)]);
    let ask = format!("/ask {HEADS} {SHAFTS}");
    // A world that has not offered recipe answers is asked nothing.
    run.type_line(&ask);
    run.advance(0.5);
    assert!(said(&run, P, "failed no_recipes"), "{:#?}", run.console(P));
    assert!(run.recipe_queries().is_empty());
    // Offered: the query names the items, and the answer comes back as the plugin's.
    run.offer_recipes();
    run.type_line(&ask);
    run.advance(0.25);
    let queries = run.recipe_queries();
    assert_eq!(queries.len(), 1, "{queries:?}");
    assert_eq!(queries[0].1, vec![HEADS, SHAFTS]);
    // Asked again at once: it waits its second.
    run.type_line(&ask);
    run.advance(0.25);
    assert_eq!(run.recipe_queries().len(), 1);
    run.answer_recipes(
        queries[0].0,
        RecipeAnswerStatus::Answered,
        vec![RecipeMatch {
            source: HEADS,
            target: SHAFTS,
            recipe: 7,
            skill: 37,
            difficulty: 150,
            chance: 0.75,
            makes_wcid: 300,
            makes_name: "Deadly Arrow".into(),
            makes_count: 100,
            fails: RecipeMatch::FAIL_SOURCE | RecipeMatch::FAIL_TARGET,
        }],
    );
    run.advance(0.25);
    assert!(
        said(
            &run,
            P,
            &format!("makes Deadly Arrow x100 from {HEADS} on {SHAFTS} at 0.75 lost true true")
        ),
        "{:#?}",
        run.console(P)
    );
    assert!(said(&run, P, "answered 1"));
    // Its second up, the waiting query goes; a world that says too soon fails it.
    run.advance(1.0);
    let queries = run.recipe_queries();
    assert_eq!(queries.len(), 2, "{queries:?}");
    run.answer_recipes(queries[1].0, RecipeAnswerStatus::TooSoon, Vec::new());
    run.advance(0.25);
    assert!(said(&run, P, "failed too_soon"), "{:#?}", run.console(P));
    // An item that is not the character's is refused at the call.
    run.type_line("/ask 12345");
    run.advance(0.25);
    assert!(
        said(&run, P, "is not the character's"),
        "{:#?}",
        run.console(P)
    );
    assert_eq!(run.recipe_queries().len(), 2);
    note_asserted(
        "plugins.actions.a-plugin-asks-the-world-what-its-items-make-once-a-second-at-most",
    );
}

fn sent(run: &PluginRun, what: &str) -> bool {
    run.sent().iter().any(|s| s == what)
}

/// Behaviour: plugins.actions.a-craft-question-about-a-plugins-own-combine-is-its-alone-to-answer
fn a_craft_question_about_a_plugins_own_combine_is_its_alone_to_answer() {
    const P: &str = "test.crafter";
    const OTHER: &str = "test.other";
    let mut run = world(&[(P, CRAFTER), (OTHER, OTHER_PLUGIN)]);
    let chance = "You determine that you have a 38 percent chance to succeed.";
    // The plugin's own combine: its question, with the server's chance, is the plugin's alone,
    // and its answer goes to the server.
    run.type_line("/answer yes");
    run.type_line(&format!("/combine {HEADS} {SHAFTS}"));
    run.advance(0.5);
    assert!(
        sent(&run, &format!("use_with_target {HEADS:#x} {SHAFTS:#x}")),
        "{:?}",
        run.sent()
    );
    run.ask_craft(0x77, chance);
    run.advance(0.5);
    assert!(
        said(&run, P, &format!("asked 119 {HEADS} on {SHAFTS} at 0.38")),
        "{:#?}",
        run.console(P)
    );
    assert!(!said(&run, OTHER, "asked"), "{:#?}", run.console(OTHER));
    assert!(sent(&run, "confirm 5 0x77 yes"), "{:?}", run.sent());
    assert!(said(&run, P, "confirmed true"), "{:#?}", run.console(P));
    // Another plugin may not answer it; unanswered, it is answered No.
    run.type_line("/answer wait");
    run.type_line(&format!("/combine {HEADS} {SHAFTS}"));
    run.advance(0.5);
    run.ask_craft(0x78, chance);
    run.advance(0.5);
    assert!(said(&run, P, "asked 120"), "{:#?}", run.console(P));
    run.type_line("/guess 120");
    run.advance(0.5);
    assert!(
        said(&run, OTHER, "guessed false not_yours"),
        "{:#?}",
        run.console(OTHER)
    );
    assert!(!sent(&run, "confirm 5 0x78 no"));
    run.advance(11.0);
    assert!(sent(&run, "confirm 5 0x78 no"), "{:?}", run.sent());
    // Long after the plugin's combine, a question is the player's: no plugin hears it, and it is
    // left to the player.
    run.advance(31.0);
    run.ask_craft(0x79, chance);
    run.advance(11.0);
    assert!(!said(&run, P, "asked 121"), "{:#?}", run.console(P));
    assert!(!run.sent().iter().any(|s| s.starts_with("confirm 5 0x79")));
    note_asserted(
        "plugins.actions.a-craft-question-about-a-plugins-own-combine-is-its-alone-to-answer",
    );
}

/// A plugin that uses one item on another (`/useon <a> <b>`) and prints how it ended.
const USER: &str = r#"
commands.add("useon", "", function(args)
	local a, b = string.match(args, "(%S+) (%S+)")
	task.spawn(function()
		print("useon", pawait(act.use_on(tonumber(a), tonumber(b))))
	end)
end)
"#;

#[test]
fn a_use_on_the_client_answers_itself_or_never_sends_is_refused_not_done() {
    const P: &str = "test.user";
    const KEY: u32 = 0x8000_0F03;
    let mut run = world(&[(P, USER)]);
    // A key on the ground: the client answers the use by picking it up, and nothing is used on
    // the target.
    run.spawn(vec![ScriptedObject {
        id: KEY,
        name: "Iron Key".into(),
        obj_type: item_type::MISC,
        place: Some((42.2, 33.80002)),
        useability: Some(0x08 | (0x08 << 16)),
        target_type: Some(item_type::MISC),
        ..ScriptedObject::default()
    }]);
    run.advance(0.5);
    run.type_line(&format!("/useon {KEY} {SHAFTS}"));
    run.advance(2.0);
    let said = run.console(P);
    assert!(
        said.iter()
            .any(|l| l.starts_with("useon\tfalse") && l.contains("refused by the client")),
        "{said:#?}"
    );
}

/// What the client sent as a use of `item` on `target`.
fn used_on(run: &PluginRun, item: u32, target: u32) -> bool {
    sent(run, &format!("use_with_target {item:#x} {target:#x}"))
}

/// A world holding the four pieces of one level VIII scroll, and their ids.
fn pieces() -> (
    PluginRun,
    &'static pyreal_automation::scribe::Recipe,
    [u32; 4],
) {
    use pyreal_automation::scribe::{name_of, recipes};
    let recipe = recipes()
        .iter()
        .find(|r| r.name == "Focus Self")
        .expect("the recipe");
    let ids = [0x8000_0F11, 0x8000_0F12, 0x8000_0F13, 0x8000_0F14];
    let mut run = world(&[]);
    run.spawn(vec![
        item(ids[0], name_of(recipe.base)),
        item(ids[1], "Mana Scarab"),
        item(ids[2], name_of(recipe.ink)),
        item(ids[3], name_of(recipe.glyph)),
    ]);
    run.advance(0.5);
    (run, recipe, ids)
}

#[test]
fn a_level_viii_scroll_is_made_in_three_combines_through_the_client() {
    use pyreal_automation::scribe::name_of;
    const INFUSED: u32 = 0x8000_0F15;
    const QUILL: u32 = 0x8000_0F16;
    const SCROLL: u32 = 0x8000_0F17;
    let (mut run, recipe, [base, scarab, ink, glyph]) = pieces();
    run.type_line("/ra scribe readafter off");
    run.type_line("/ra scribe make focus self");
    run.advance(1.0);
    for (from, onto, made, class) in [
        (base, scarab, INFUSED, recipe.infused),
        (INFUSED, ink, QUILL, recipe.quill),
        (QUILL, glyph, SCROLL, recipe.scroll),
    ] {
        assert!(
            used_on(&run, from, onto),
            "{from:#x} on {onto:#x}: {:?} {:?}",
            run.sent(),
            run.printed()
        );
        run.remove(from);
        run.remove(onto);
        run.spawn(vec![item(made, name_of(class))]);
        run.advance(2.0);
    }
    assert!(
        run.printed()
            .iter()
            .any(|l| l.contains("Made 1 scroll(s).")),
        "{:#?}",
        run.printed()
    );
}

#[test]
fn a_combine_the_server_gives_a_chance_of_is_answered_no_and_ends_the_crafting() {
    let (mut run, _, [base, scarab, ..]) = pieces();
    run.type_line("/ra scribe make focus self");
    run.advance(0.5);
    assert!(used_on(&run, base, scarab), "{:?}", run.sent());
    run.ask_craft(
        0x91,
        "You determine that you have a 38 percent chance to succeed.",
    );
    run.advance(1.0);
    assert!(sent(&run, "confirm 5 0x91 no"), "{:?}", run.sent());
    assert!(
        run.printed().iter().any(|l| l.contains("only 38%")),
        "{:#?}",
        run.printed()
    );
}

#[test]
fn other_automation_is_paused_while_scrolls_are_made_and_resumes_after() {
    use pyreal_automation::Phase;
    use pyreal_plugin_api::BotFeature;
    use pyreal_plugin_host::automation::Ask;
    let (mut run, _, _) = pieces();
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Loot, true));
    run.advance(0.5);
    let phase = |run: &mut PluginRun| {
        run.host()
            .automation()
            .expect("an engine for the character")
            .engine
            .phase()
    };
    run.type_line("/ra scribe make focus self");
    run.advance(0.5);
    assert!(matches!(phase(&mut run), Phase::Paused { until: None }));
    run.type_line("/ra scribe stop");
    // The combine under way makes nothing here, so its wait runs out.
    run.advance(30.0);
    assert!(!matches!(phase(&mut run), Phase::Paused { .. }));
    assert!(
        run.printed()
            .iter()
            .any(|l| l.contains("Scroll crafting: Made 0")),
        "{:#?}",
        run.printed()
    );
}

/// A line from the server in the chat, as a craft's result is said.
fn server_line(run: &mut PluginRun, text: &str) {
    run.server_says(&[pyreal_testkit::plugins::ui_event(
        &pyreal_protocol::comms::CommunicationTextboxString {
            text: text.into(),
            text_type: 0,
        },
    )]);
}

fn printed(run: &PluginRun, line: &str) -> bool {
    run.printed().iter().any(|l| l.contains(line))
}

#[test]
fn auto_confirm_crafting_says_yes_to_the_players_own_combine_at_its_percent_or_better() {
    let mut run = world(&[]);
    let at = |n: u32| format!("You determine that you have a {n} percent chance to succeed.");
    run.type_line("/ra autoconfirm 80");
    run.advance(0.5);
    run.ask_craft(0x81, &at(85));
    run.advance(0.5);
    assert!(sent(&run, "confirm 5 0x81 yes"), "{:?}", run.sent());
    assert!(
        printed(&run, "Auto-confirm crafting said Yes to a 85% chance."),
        "{:#?}",
        run.printed()
    );
    // A lower chance is left to the player, and so is every one once it is off.
    run.ask_craft(0x82, &at(60));
    run.advance(2.0);
    assert!(!run.sent().iter().any(|s| s.starts_with("confirm 5 0x82")));
    run.type_line("/ra autoconfirm off");
    run.advance(0.5);
    run.ask_craft(0x83, &at(95));
    run.advance(2.0);
    assert!(!run.sent().iter().any(|s| s.starts_with("confirm 5 0x83")));
}

#[test]
fn a_kit_is_made_by_hand_in_two_combines_through_the_client() {
    use pyreal_automation::kits::{
        COMBINED_HERBS, PLENTIFUL_HEALING_KIT, RECIPES, SOFT_BANDAGES, TREATED_HYSSOP,
        TREATED_MANDRAKE,
    };
    const BANDAGES: u32 = 0x8000_0F21;
    const HYSSOP: u32 = 0x8000_0F22;
    const MANDRAKE: u32 = 0x8000_0F23;
    const HERBS: u32 = 0x8000_0F24;
    const KIT: u32 = 0x8000_0F25;
    let mut run = world(&[]);
    run.spawn(vec![
        item(BANDAGES, SOFT_BANDAGES.name),
        item(HYSSOP, TREATED_HYSSOP.name),
        item(MANDRAKE, TREATED_MANDRAKE.name),
    ]);
    run.advance(1.5);
    // The scripted character's skills are not read, so the floor is set to go without them.
    run.type_line("/ra kits floor 0");
    run.type_line("/ra kits make 1");
    run.advance(1.0);
    assert!(
        used_on(&run, MANDRAKE, HYSSOP),
        "{:?} {:#?}",
        run.sent(),
        run.printed()
    );
    let steps = RECIPES[0].steps;
    run.remove(MANDRAKE);
    run.remove(HYSSOP);
    run.spawn(vec![item(HERBS, COMBINED_HERBS.name)]);
    server_line(&mut run, steps[0].success);
    run.advance(2.0);
    assert!(used_on(&run, HERBS, BANDAGES), "{:?}", run.sent());
    run.remove(HERBS);
    run.remove(BANDAGES);
    run.spawn(vec![item(KIT, PLENTIFUL_HEALING_KIT.name)]);
    server_line(&mut run, steps[1].success);
    run.advance(2.0);
    assert!(
        printed(
            &run,
            "Make kits: Made 1 Plentiful Healing Kit, no combine failed. It stopped because it \
             made the 1 asked for."
        ),
        "{:#?}",
        run.printed()
    );
}

#[test]
fn ammo_by_hand_reads_the_bow_with_auto_combat_off() {
    let mut run = world(&[]);
    run.spawn(vec![ScriptedObject {
        id: 0x8000_0F41,
        name: "Longbow".into(),
        obj_type: item_type::MISSILE_WEAPON,
        locations: Some(pyreal_rules::slots::loc::MISSILE_WEAPON),
        worn: true,
        combat_use: Some(2),
        ammo_type: Some(1),
        ..ScriptedObject::default()
    }]);
    run.advance(1.5);
    run.type_line("/ra ammo");
    run.type_line("/ra ammo make");
    run.advance(1.0);
    assert!(
        printed(&run, "carried for the launcher in hand")
            && printed(&run, "Make ammo when low is off")
            && printed(&run, "Make ammo now makes Deadly Arrow"),
        "{:#?}",
        run.printed()
    );
    assert!(!printed(&run, "There is no bow"), "{:#?}", run.printed());
}

#[test]
fn a_full_pack_makes_no_kit() {
    use pyreal_automation::kits::{SOFT_BANDAGES, TREATED_HYSSOP, TREATED_MANDRAKE};
    let mut run = world(&[]);
    let two = |id: u32, name: &str| ScriptedObject {
        stack: Some(2),
        ..item(id, name)
    };
    run.spawn(vec![
        two(0x8000_0F21, SOFT_BANDAGES.name),
        two(0x8000_0F22, TREATED_HYSSOP.name),
        two(0x8000_0F23, TREATED_MANDRAKE.name),
    ]);
    run.spawn(
        (0..102)
            .map(|i| item(0x8000_1000 + i, "Leather Cap"))
            .collect(),
    );
    run.advance(1.5);
    run.type_line("/ra kits floor 0");
    run.type_line("/ra kits make 1");
    run.advance(1.0);
    assert!(
        printed(
            &run,
            "a free pack slot is required for the Combined Hyssop and Mandrake"
        ),
        "{:#?}",
        run.printed()
    );
}

#[test]
fn kits_by_hand_wait_for_a_stopped_run_and_the_low_makers_say_what_they_wait_for() {
    use pyreal_plugin_api::BotFeature;
    use pyreal_plugin_host::automation::Ask;
    let mut run = world(&[]);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Combat, true));
    run.advance(1.0);
    run.type_line("/ra kits make 1");
    run.advance(0.5);
    assert!(
        printed(
            &run,
            "Kits are made only while the run is stopped, so stop it first."
        ),
        "{:#?}",
        run.printed()
    );
    // Make kits when low and Make ammo when low work while the run is going.
    run.type_line("/ra kits auto on");
    run.type_line("/ra ammo auto on");
    run.advance(1.0);
    run.type_line("/ra kits auto status");
    run.type_line("/ra ammo auto status");
    run.advance(0.5);
    assert!(
        !printed(&run, "Waiting because the run is stopped."),
        "{:#?}",
        run.printed()
    );
}

#[test]
fn the_tinkering_calculators_plan_is_applied_through_the_client_after_an_assessment() {
    use pyreal_automation::tinker::material::STEEL;
    const CAP: u32 = 0x8000_0F31;
    const BAG: u32 = 0x8000_0F32;
    let mut run = world(&[]);
    run.spawn(vec![
        ScriptedObject {
            id: CAP,
            name: "Leather Cap".into(),
            obj_type: item_type::ARMOR,
            container: Some(SCRIPTED_PLAYER),
            workmanship: Some(5.0),
            material: Some(52),
            ints: vec![(105, 5)],
            ..ScriptedObject::default()
        },
        // The scripted character's skills are not read, so the bag is one that can't fail.
        ScriptedObject {
            id: BAG,
            name: "Foolproof Steel".into(),
            obj_type: item_type::TINKERING_MATERIAL,
            container: Some(SCRIPTED_PLAYER),
            material: Some(STEEL),
            workmanship: Some(8.0),
            structure: Some(100),
            target_type: Some(item_type::ARMOR),
            ..item(BAG, "Foolproof Steel")
        },
    ]);
    run.advance(1.5);
    run.type_line("/ra tinker count steel 1");
    // The cap's tinks are not known yet, so nothing is applied before it is assessed.
    run.type_line("/ra tinker apply");
    run.advance(1.0);
    assert!(!used_on(&run, BAG, CAP), "{:?}", run.sent());
    assert!(
        printed(
            &run,
            "Select Assess to determine the tink count for the Leather Cap."
        ),
        "{:#?}",
        run.printed()
    );
    run.type_line("/ra tinker assess");
    run.advance(2.0);
    run.type_line("/ra tinker apply");
    run.advance(1.0);
    assert!(
        used_on(&run, BAG, CAP),
        "{:?} {:#?}",
        run.sent(),
        run.printed()
    );
    run.remove(BAG);
    server_line(
        &mut run,
        "Tester successfully applies the Steel Salvage (workmanship 8.00) to the Leather Cap.",
    );
    run.advance(2.0);
    assert!(
        printed(
            &run,
            "Tinkering: 1 bag of salvage applied to the Leather Cap. Tinkering stopped because all \
             planned steps have been attempted."
        ),
        "{:#?}",
        run.printed()
    );
    // Its tinks changed, so it is assessed again by itself once the run ends.
    let asked = |run: &PluginRun| {
        run.sent()
            .iter()
            .filter(|l| l.as_str() == format!("appraise {CAP:#x}"))
            .count()
    };
    run.advance(1.5);
    assert_eq!(asked(&run), 2, "{:?}", run.sent());
}

type Stop<'a> = &'a dyn Fn(&mut PluginRun);

/// Kits, ammunition and a tinkering plan made by hand: Stop All, the panic key and RynthSuite
/// turned off end each before its next combine, and turning it on again starts none.
#[test]
fn a_stop_ends_what_is_crafted_by_hand() {
    use pyreal_automation::kits::{RECIPES, SOFT_BANDAGES, TREATED_HYSSOP, TREATED_MANDRAKE};
    use pyreal_automation::tinker::material::STEEL;
    use pyreal_plugin_host::automation::Ask;
    let few = |id: u32, name: &str| ScriptedObject {
        stack: Some(5),
        ..item(id, name)
    };
    let bag = |id: u32| ScriptedObject {
        obj_type: item_type::TINKERING_MATERIAL,
        material: Some(STEEL),
        workmanship: Some(8.0),
        structure: Some(100),
        target_type: Some(item_type::ARMOR),
        ..item(id, "Foolproof Steel")
    };
    let crafts = [
        (
            "kits",
            vec![
                few(0x8000_0F21, SOFT_BANDAGES.name),
                few(0x8000_0F22, TREATED_HYSSOP.name),
                few(0x8000_0F23, TREATED_MANDRAKE.name),
            ],
            vec!["/ra kits floor 0", "/ra kits make 3"],
            RECIPES[0].steps[0].success,
        ),
        (
            "ammo",
            vec![
                ScriptedObject {
                    obj_type: item_type::MISSILE_WEAPON,
                    locations: Some(pyreal_rules::slots::loc::MISSILE_WEAPON),
                    worn: true,
                    combat_use: Some(2),
                    ammo_type: Some(1),
                    ..item(0x8000_0F41, "Longbow")
                },
                few(0x8000_0F42, "Bundle of Deadly Arrowheads"),
                few(0x8000_0F43, "Bundle of Arrowshafts"),
            ],
            vec!["/ra ammo make"],
            "",
        ),
        (
            "tinker",
            vec![
                ScriptedObject {
                    obj_type: item_type::ARMOR,
                    workmanship: Some(5.0),
                    material: Some(52),
                    ints: vec![(105, 5)],
                    ..item(0x8000_0F31, "Leather Cap")
                },
                bag(0x8000_0F32),
                bag(0x8000_0F33),
            ],
            vec![
                "/ra tinker count steel 2",
                "/ra tinker assess",
                "",
                "/ra tinker apply",
            ],
            "Tester successfully applies the Steel Salvage (workmanship 8.00) to the Leather Cap.",
        ),
    ];
    let ask = |a: Ask| move |run: &mut PluginRun| run.host().ask_automation(a);
    let nothing = |_: &mut PluginRun| {};
    let off_and_on = |run: &mut PluginRun| {
        run.host().set_automations_allowed(false);
        run.advance(3.0);
        run.host().set_automations_allowed(true);
    };
    let hows: [(&str, Stop<'_>, bool); 6] = [
        ("nothing", &nothing, false),
        ("Stop All", &ask(Ask::StopAll), false),
        ("Panic", &ask(Ask::Panic), false),
        ("RynthSuite off", &off_and_on, false),
        ("Stop All", &ask(Ask::StopAll), true),
        ("RynthSuite off", &off_and_on, true),
    ];
    for (how, stop, run_on) in hows {
        // Only ammunition is made by hand with the run on.
        for (what, held, words, result) in crafts.iter().filter(|c| !run_on || c.0 == "ammo") {
            let mut run = world(&[]);
            run.spawn(held.clone());
            run.advance(1.5);
            for w in words {
                if w.is_empty() {
                    run.advance(2.0);
                } else {
                    run.type_line(w);
                }
            }
            if run_on {
                run.host()
                    .ask_automation(Ask::Switch(pyreal_plugin_api::BotFeature::Combat, true));
            }
            let used = |run: &PluginRun| {
                run.sent()
                    .iter()
                    .filter(|l| l.starts_with("use_with_target"))
                    .count()
            };
            for _ in 0..100 {
                if used(&run) > 0 {
                    break;
                }
                run.advance(0.05);
            }
            stop(&mut run);
            run.advance(0.2);
            if *what == "tinker" {
                run.remove(0x8000_0F32);
            }
            if !result.is_empty() {
                server_line(&mut run, result);
            }
            run.advance(20.0);
            assert_eq!(
                used(&run) == 1,
                how != "nothing",
                "{what} {how}, run on {run_on}: {:?} {:#?}",
                run.sent(),
                run.printed()
            );
        }
    }
}
