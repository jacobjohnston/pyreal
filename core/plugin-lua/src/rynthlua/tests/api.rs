//! The script API: what each part answers, and what a script cannot reach.

use pyreal_plugin_api::Value;

use super::combat::asked;
use super::host::{Host, Script, COINS, DRUDGE};
use crate::rynthlua::EXEC;

/// RynthLua's own examples, as it ships them (MIT, `examples/LICENSE`).
const EXAMPLES: [(&str, &str); 11] = [
    ("actions-demo", include_str!("../examples/actions-demo.lua")),
    (
        "character-demo",
        include_str!("../examples/character-demo.lua"),
    ),
    (
        "combat-handler",
        include_str!("../examples/combat-handler.lua"),
    ),
    ("hud-demo", include_str!("../examples/hud-demo.lua")),
    (
        "hunt-settings",
        include_str!("../examples/hunt-settings.lua"),
    ),
    ("item-icons", include_str!("../examples/item-icons.lua")),
    ("library-demo", include_str!("../examples/library-demo.lua")),
    ("salvage-list", include_str!("../examples/salvage-list.lua")),
    ("smoke-test", include_str!("../examples/smoke-test.lua")),
    ("world-demo", include_str!("../examples/world-demo.lua")),
    ("xp-tracker", include_str!("../examples/xp-tracker.lua")),
];

#[test]
fn rynthluas_examples_run() {
    for (name, source) in EXAMPLES {
        let mut s = Script::named(name, source);
        s.run(60, 100);
        if name == "hunt-settings" {
            s.send(
                "command",
                Value::map().with("name", "hunt").with("args", ""),
            );
            s.run(10, 100);
        }
        let said = s.said();
        let bad: Vec<_> = said
            .iter()
            .filter(|l| {
                ["error: ", "FAIL", "hud "]
                    .iter()
                    .any(|bad| l.starts_with(bad))
            })
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:#?}");
        if name == "combat-handler" {
            assert_eq!(said, ["combat handlers on"]);
            s.send("rynth.combat", asked(1, "attack"));
            s.run(2, 10);
            assert_eq!(
                s.host.replies,
                [Value::map()
                    .with("seq", 1_i64)
                    .with("kind", "attack")
                    .with("spell", 0_i64)]
            );
        }
        let window = source.contains("OnRender");
        assert_eq!(s.host.frame.is_some(), window, "{name} draws");
    }
}

/// Every name in RynthLua's own type files answers, but for those written here.
#[test]
fn every_documented_name_is_there() {
    /// Read as `Class.Name` from what the walk prints, and why each is so.
    const LEFT_OUT: [&str; 2] = [
        // Answer nil while there is nothing to tell.
        "missing Action.Result",
        "missing Hud.LastError",
    ];
    let names = include_str!("names.txt");
    let walk = include_str!("names.lua");
    let mut host = Host::in_world();
    host.vendor = Value::from_json(
        r#"{"id":2147483664,"name":"Shop","categories":1,"min_value":0,"max_value":100,
        "buy_rate":0.8,"sell_rate":1.2,"magic":true,"currency":null,
        "stock":[{"id":9,"name":"Bread","amount":3,"price":2,"wcid":4,"type":32}]}"#,
    )
    .expect("the fixture reads");
    let mut s = Script::on(host, &format!("NAMES = [==[\n{names}]==]\n{walk}"));
    s.run(10, 300);
    changes(&mut s);
    s.run(10, 300);
    s.send(EXEC, Value::map().with("code", "walk()"));
    s.run(20, 100);
    let said = s.said();
    assert_eq!(said.last(), Some(&"walked"), "{said:?}");
    let missing: Vec<_> = said
        .iter()
        .filter(|l| !LEFT_OUT.iter().any(|x| l.starts_with(x)))
        .collect();
    assert_eq!(missing, [&"walked"]);
}

/// Something of each kind a script can hear of happens.
fn changes(s: &mut Script) {
    s.host.objects.entry(DRUDGE).and_modify(|o| {
        let p = o.get("position").clone().with("x", 40.0).with("ns", 42.7);
        *o = std::mem::take(o).with("position", p);
    });
    let player = std::mem::take(&mut s.host.player);
    s.host.player = player
        .with("level", 21_i64)
        .with("combat_mode", 8_i64)
        .with("vitae", 0.95)
        .with(
            "health",
            Value::map().with("current", 50_i64).with("max", 100_i64),
        )
        .with(
            "xp",
            Value::map()
                .with("total", 2000_i64)
                .with("unassigned", 60_i64),
        )
        .with(
            "luminance",
            Value::map().with("earned", 5_i64).with("max", 10_i64),
        )
        .with("enchantments", Value::List(vec![]));
    s.host.trade =
        Value::from_json(r#"{"partner":1342177282,"mine":[],"theirs":[]}"#).expect("reads");
    s.send(
        "rynth.trade",
        Value::map()
            .with("what", "opened")
            .with("who", 0x5000_0002_u32),
    );
    s.send("rynth.combat", asked(1, "attack"));
    s.host.open = COINS.into();
    let id = |id: u32| Value::map().with("id", id);
    s.send("world.object_created", id(DRUDGE));
    s.send("world.object_removed", id(0x8000_0099));
    s.send(
        "world.selection_changed",
        id(DRUDGE).with("previous", 0_i64),
    );
    s.send(
        "chat.line",
        Value::map()
            .with("text", "Tester says, \"hello\"")
            .with("type", 2_i64),
    );
    s.send("chat.input", Value::map().with("text", "/lua list"));
    s.send(
        "character.enchantment_removed",
        Value::map().with("spell", 2_i64),
    );
    s.send("character.death", Value::map());
    s.send(
        "game.confirm",
        Value::map()
            .with("id", 1_i64)
            .with("type", 1_i64)
            .with("text", "Sure?"),
    );
    s.run(20, 300);
    s.send("session.logout", Value::map());
    s.send("session.login", Value::map());
}
