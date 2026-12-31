//! What a plugin that declares API 0.17 gets: orders of its own at a shop, a shot that waits for the
//! stance, the off hand, sitting, the inventory filter, and what objects, spells and enchantments
//! tell. Ported from Dereth 3e3bfd80f.

use pyreal_plugin_host::Package;
use pyreal_primitives::{ObjectId, ServerTime};
use pyreal_rules::slots::loc;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{
    PluginRun, ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER, START_EW, START_NS,
};

const ID: &str = "test.api17";
const DRUDGE: u32 = 0x8000_0201;
const VENDOR: u32 = 0x8000_0300;
const BREAD: u32 = 0x8000_0302;
const DAGGER: u32 = 0x8000_0310;
const OTHER_DAGGER: u32 = 0x8000_0311;

const MANIFEST: &str =
    "id = \"test.api17\"\nname = \"Api17\"\nversion = \"1.0.0\"\napi = \"0.17\"\n\
    [permissions]\n\"act.interactive\" = \"t\"\n\"auto.combat\" = \"t\"\n\"auto.vendor\" = \"t\"\n\
    \"auto.nav\" = \"t\"\n\"auto.loot\" = \"t\"\n";

/// Each command tells its action's name and how it settled.
const TELL: &str = r#"
local function tell(name, promise)
	task.spawn(function() print(name, pawait(promise)) end)
end
"#;

/// A plugin of `main` on a character among `objects`.
fn run(main: &str, objects: Vec<ScriptedObject>) -> PluginRun {
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "api17".into(),
        files: [
            ("plugin.toml".to_owned(), MANIFEST.as_bytes().to_vec()),
            ("main.lua".to_owned(), format!("{TELL}{main}").into_bytes()),
        ]
        .into(),
    });
    run.scripted_world("Tester", objects);
    run.advance(0.5);
    run
}

fn held(id: u32, name: &str, obj_type: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    }
}

/// The lines the plugin printed for `name`'s settling.
fn settled(run: &PluginRun, name: &str) -> Vec<String> {
    let start = format!("{name}\t");
    let mut lines = run.console(ID);
    lines.retain(|l| l.starts_with(&start));
    lines
}

const SHOPPER: &str = r#"
commands.add("visit", "", function() tell("visit", act.use(0x80000300)) end)
commands.add("buy", "", function() tell("buy", vendor.buy({{ id = 0x80000302, count = 2 }})) end)
commands.add("sell", "", function() tell("sell", vendor.sell({ 0x80000310 })) end)
commands.add("close", "", function() tell("close", vendor.close()) end)
"#;

/// The character with `coins` at an open shop that has bread, and two daggers it may sell there.
fn shopping(coins: i32) -> PluginRun {
    let mut run = run(
        SHOPPER,
        vec![
            ScriptedObject {
                id: VENDOR,
                name: "Tester the Shopkeeper".into(),
                obj_type: item_type::CREATURE,
                place: Some((START_NS, START_EW + 1.0 / 240.0)),
                vendor: Some(ScriptedVendor {
                    buys: item_type::MELEE_WEAPON,
                    ..Default::default()
                }),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                value: 10,
                container: Some(VENDOR),
                ..held(BREAD, "Bread", item_type::FOOD)
            },
            ScriptedObject {
                value: 50,
                ..held(DAGGER, "Rusty Dagger", item_type::MELEE_WEAPON)
            },
            ScriptedObject {
                value: 50,
                ..held(OTHER_DAGGER, "Rusty Dagger", item_type::MELEE_WEAPON)
            },
        ],
    );
    run.set_coins(coins);
    run.type_line("/visit");
    run.advance(1.0);
    assert!(run.world_mut().shop.is_open(), "{:?}", run.console(ID));
    run
}

fn asked_to(run: &PluginRun, start: &str) -> usize {
    run.sent().iter().filter(|s| s.starts_with(start)).count()
}

#[test]
fn an_order_buys_more_than_one_of_something_that_does_not_stack() {
    let mut run = shopping(1000);
    run.type_line("/buy");
    run.advance(1.0);
    assert_eq!(run.coins(), 980, "{:?}", run.sent());
    assert!(run.sent().iter().any(|s| s.ends_with("0x80000302x2")));
    assert!(run.world_mut().shop.buy_list.is_empty());
}

#[test]
fn a_refused_order_leaves_no_cart_and_the_shop_closes() {
    let mut run = shopping(0);
    run.type_line("/buy");
    run.advance(1.0);
    assert_eq!(asked_to(&run, "vendor_buy"), 0, "{:?}", run.sent());
    assert!(run.world_mut().shop.buy_list.is_empty());
    run.type_line("/close");
    run.advance(1.0);
    assert!(!run.world_mut().shop.is_open(), "{:?}", run.console(ID));
}

#[test]
fn an_order_never_sends_or_clears_what_the_player_put_in_a_cart() {
    for sell in [true, false] {
        let mut run = shopping(1000);
        let row = (ObjectId(if sell { OTHER_DAGGER } else { BREAD }), 1);
        let shop = &mut run.world_mut().shop;
        if sell {
            shop.sell_list.push(row);
        } else {
            shop.buy_list.push(row);
        }
        run.type_line(if sell { "/sell" } else { "/buy" });
        run.advance(1.0);
        run.type_line("/close");
        run.advance(0.5);
        assert_eq!(asked_to(&run, "vendor_"), 0, "{:?}", run.sent());
        let shop = &run.world_mut().shop;
        assert!(shop.is_open());
        let cart = if sell {
            &shop.sell_list
        } else {
            &shop.buy_list
        };
        assert_eq!(*cart, [row]);
        let lines = run.console(ID);
        let told = lines.iter().filter(|s| s.contains("pending cart")).count();
        assert_eq!(told, 2, "{lines:?}");
    }
}

#[test]
fn a_sale_that_waited_goes_to_no_other_shop() {
    use pyreal_client_model::inventory::requests::InventoryRequest;
    let mut run = shopping(1000);
    run.world_mut().request_lock.record(
        ObjectId(OTHER_DAGGER),
        InventoryRequest::ShopEvent,
        ServerTime(0.0),
    );
    run.type_line("/sell");
    run.world_mut().shop.vendor_id = Some(ObjectId(0x8000_0999));
    run.world_mut().request_lock.clear();
    run.advance(1.0);
    assert_eq!(asked_to(&run, "vendor_sell"), 0, "{:?}", run.sent());
    let sold = settled(&run, "sell");
    assert!(sold[0].contains("vendor changed"), "{sold:?}");
}

#[test]
fn a_shot_waits_briefly_for_the_missile_stance() {
    use pyreal_client_model::combat::{CombatMode, MISSILE_READY_STYLES, MOTION_READY};
    let main = r#"
commands.add("shoot", "", function() tell("shot", combat.attack(0x80000201, { power = 0.5 })) end)
commands.add("cease", "", function() combat.stop() end)
"#;
    for (case, expected) in [
        ("moving", "shot\ttrue"),
        ("changing stance", "shot\ttrue"),
        ("stopped", "shot\tfalse\tstopped"),
        ("not ready", "shot\tfalse\trefused by the client"),
        ("gone", "shot\tfalse\ttarget_gone"),
    ] {
        let mut run = run(
            main,
            vec![ScriptedObject {
                id: DRUDGE,
                name: "Drudge".into(),
                obj_type: item_type::CREATURE,
                bitfield: pyreal_rules::weenie::bitfield::ATTACKABLE,
                place: Some((START_NS + 5.0 / 240.0, START_EW)),
                ..ScriptedObject::default()
            }],
        );
        let stance = &mut run.world_mut().combat;
        stance.combat_mode = CombatMode::Missile;
        if case == "changing stance" {
            stance.current_style = 0;
        } else {
            stance.current_style = MISSILE_READY_STYLES[0];
            stance.forward_command = 0;
        }
        run.type_line("/shoot");
        run.advance(0.2);
        assert!(settled(&run, "shot").is_empty(), "{case}");
        match case {
            "stopped" => run.type_line("/cease"),
            "gone" => run.remove(DRUDGE),
            _ => {}
        }
        if case != "not ready" {
            let stance = &mut run.world_mut().combat;
            stance.current_style = MISSILE_READY_STYLES[0];
            stance.forward_command = MOTION_READY;
        }
        run.advance(3.0);
        let shots = settled(&run, "shot");
        assert_eq!(shots.len(), 1, "{case} {shots:?}");
        assert!(shots[0].starts_with(expected), "{case} {shots:?}");
        assert_eq!(
            asked_to(&run, "missile_attack"),
            usize::from(expected.contains("true")),
            "{case} {:?}",
            run.sent()
        );
    }
}

#[test]
fn a_weapon_goes_to_the_off_hand_only_when_asked_and_only_if_it_fits() {
    let main = r#"
commands.add("second", "", function() tell("off", items.wield(0x80000310, { offhand = true })) end)
commands.add("eaten", "", function() tell("bread", items.wield(0x80000302, { offhand = true })) end)
commands.add("first", "", function() tell("main", items.wield(0x80000311)) end)
"#;
    let dagger = |id| ScriptedObject {
        locations: Some(loc::MELEE_WEAPON),
        ..held(id, "Rusty Dagger", item_type::MELEE_WEAPON)
    };
    let mut run = run(
        main,
        vec![
            dagger(DAGGER),
            dagger(OTHER_DAGGER),
            held(BREAD, "Bread", item_type::FOOD),
        ],
    );
    run.world_mut().era_features.dual_wield = true;
    for line in ["/first", "/second", "/eaten"] {
        run.type_line(line);
        run.advance(1.5);
    }
    let sent = run.sent();
    assert!(
        sent.contains(&format!("wield {DAGGER:#x} {:#x}", loc::SHIELD)),
        "{sent:?} {:?}",
        run.console(ID)
    );
    assert!(
        sent.contains(&format!("wield {OTHER_DAGGER:#x} {:#x}", loc::MELEE_WEAPON)),
        "{sent:?}"
    );
    assert_eq!(asked_to(&run, "wield"), 2, "{sent:?}");
    let console = run.console(ID);
    let why = "dual wield requires a one-handed melee weapon";
    assert!(console.iter().any(|l| l.contains(why)), "{console:?}");
}

#[test]
fn a_character_sits_until_the_plugin_stops_or_the_player_moves() {
    let main = r#"
commands.add("rest", "", function() tell("rest", nav.sit()) end)
commands.add("rise", "", function() nav.stop() end)
"#;
    for (case, why) in [("stop", "stopped"), ("move", "interrupted")] {
        let mut run = run(main, Vec::new());
        run.type_line("/rest");
        run.advance(2.0);
        assert_eq!(run.moves(), ["sit"], "{case}");
        assert!(settled(&run, "rest").is_empty(), "{case}");
        if case == "stop" {
            run.type_line("/rise");
        } else {
            run.player_moves();
        }
        run.advance(0.5);
        assert_eq!(run.moves(), ["sit", "stand"], "{case}");
        assert_eq!(settled(&run, "rest"), [format!("rest\tfalse\t{why}")]);
    }
}

#[test]
fn the_inventory_filter_tells_what_is_held_and_worn_from_what_lies_loose() {
    let main = r#"
commands.add("owned", "", function()
	for _, own in ipairs({ true, false }) do
		local ids = {}
		for _, o in ipairs(game.world:find({ inventory = own, class = "MeleeWeapon" })) do
			table.insert(ids, string.format("%x", o.id))
		end
		print(table.concat(ids, ","))
	end
end)
"#;
    let sword = |id| held(id, "Sword", item_type::MELEE_WEAPON);
    let mut run = run(
        main,
        vec![
            held(0x8000_0010, "Bag", item_type::CONTAINER),
            ScriptedObject {
                worn: true,
                locations: Some(loc::MELEE_WEAPON),
                ..sword(0x8000_0011)
            },
            ScriptedObject {
                container: Some(0x8000_0010),
                ..sword(0x8000_0012)
            },
            ScriptedObject {
                container: None,
                place: Some((START_NS, START_EW)),
                ..sword(0x8000_0013)
            },
        ],
    );
    run.type_line("/owned");
    assert_eq!(run.console(ID), ["80000011,80000012", "80000013"]);
}

#[test]
fn an_appraised_armor_tells_its_levels_and_an_enchantment_its_caster() {
    let main = r#"
commands.add("look", "", function()
	local it = game.world:get(0x80000400)
	print("before", it.armor_levels)
	task.spawn(function()
		await(act.appraise(it.id))
		print("after", table.concat(game.world:get(0x80000400).armor_levels, " "))
	end)
end)
commands.add("buffs", "", function()
	for _, e in ipairs(game.player.enchantments) do print("buff", e.spell, e.caster) end
end)
"#;
    let coat = ScriptedObject {
        armor_levels: Some([1, 2, 3, 4, 5, 6, 7, 8, 9]),
        ..held(0x8000_0400, "Coat", item_type::ARMOR)
    };
    let mut run = run(main, vec![coat]);
    run.type_line("/look");
    run.advance(1.0);
    run.receive_buff(0x5000_1234, 1133, 1800.0);
    run.type_line("/buffs");
    assert_eq!(
        run.console(ID),
        [
            "before\tnil".to_owned(),
            "after\t1 2 3 4 5 6 7 8 9".to_owned(),
            format!("buff\t1133\t{}", 0x5000_1234),
        ]
    );
}

/// The equipment slots the API names are the game's own location bits, and no plugin changes them.
#[test]
fn the_equipment_slots_the_api_names_are_the_games_location_bits() {
    use pyreal_plugin_api::slots::slot;
    for (name, bits) in [
        ("head_wear", loc::HEAD_WEAR),
        ("chest_wear", loc::CHEST_WEAR),
        ("foot_wear", loc::FOOT_WEAR),
        ("chest_armor", loc::CHEST_ARMOR),
        ("lower_leg_armor", loc::LOWER_LEG_ARMOR),
        ("neck_wear", loc::NECK_WEAR),
        ("wrist_wear_left", loc::WRIST_WEAR_LEFT),
        ("finger_wear_right", loc::FINGER_WEAR_RIGHT),
        ("melee_weapon", loc::MELEE_WEAPON),
        ("shield", loc::SHIELD),
        ("missile_weapon", loc::MISSILE_WEAPON),
        ("missile_ammo", loc::MISSILE_AMMO),
        ("held", loc::HELD),
        ("two_handed", loc::TWO_HANDED),
        ("trinket", loc::TRINKET_ONE),
        ("cloak", loc::CLOAK),
        ("sigil_three", loc::SIGIL_THREE),
        ("armor", loc::ARMOR),
        ("clothing", loc::CLOTHING),
        ("wearable", loc::WEARABLE),
        ("weapon", loc::WEAPON),
    ] {
        assert_eq!(slot(name), Some(bits), "{name}");
    }
    let run = run(
        "print(game.slots.missile_ammo)\n\
         print((pcall(function() game.slots.missile_ammo = 1 end)))\n\
         print(game.slots.missile_ammo)\n",
        Vec::new(),
    );
    assert_eq!(run.console(ID), ["8388608", "false", "8388608"]);
}

/// A plugin asks to drop, move, merge, give and wield an item that went a moment before. Each
/// fails and nothing is sent, so the client's one-item-at-a-time lock is not left waiting for an
/// answer that never comes: the next item is dropped as usual.
#[test]
fn an_item_that_is_gone_is_asked_for_nothing_and_leaves_the_next_request_free() {
    const TOKEN: u32 = 0x8000_0F21;
    const OTHER: u32 = 0x8000_0F22;
    let main = format!(
        r#"
commands.add("drop", "", function() tell("drop", items.drop({TOKEN})) end)
commands.add("move", "", function() tell("move", items.move({TOKEN})) end)
commands.add("merge", "", function() tell("merge", items.merge({TOKEN}, {OTHER}, 1)) end)
commands.add("give", "", function() tell("give", items.give({TOKEN}, {DRUDGE})) end)
commands.add("wield", "", function() tell("wield", items.wield({TOKEN})) end)
commands.add("other", "", function() tell("other", items.drop({OTHER})) end)
"#
    );
    let held = |id: u32, name: &str| ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MISC,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    };
    let drudge = ScriptedObject {
        id: DRUDGE,
        name: "Drudge".into(),
        obj_type: item_type::CREATURE,
        place: Some((START_NS + 0.01, START_EW + 0.01)),
        ..ScriptedObject::default()
    };
    let mut run = run(
        &main,
        vec![held(TOKEN, "Token"), held(OTHER, "Other"), drudge],
    );
    run.advance(0.5);
    run.remove(TOKEN);
    let sent = run.requests().len();
    for verb in ["drop", "move", "merge", "give", "wield"] {
        run.type_line(&format!("/{verb}"));
        run.advance(1.0);
        assert_eq!(
            run.console(ID).last().map(String::as_str),
            Some(format!("{verb}\tfalse\trefused by the client").as_str()),
        );
        assert!(run.world_mut().request_lock.is_idle(), "{verb}");
    }
    assert_eq!(run.requests().len(), sent, "nothing was sent");
    run.type_line("/other");
    run.advance(1.0);
    assert!(
        matches!(run.requests().last(), Some(pyreal_client_model::Request::DropItem(m)) if m.item.0 == OTHER),
        "an item still held is asked for"
    );
}
