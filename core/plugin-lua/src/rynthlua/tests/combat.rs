//! The handlers that choose Auto-Combat's and Auto-Heal's spells.

use pyreal_plugin_api::Value;

use super::host::{Host, Script, DRUDGE};
use crate::rynthlua::EXEC;

/// Pyreal asks for the spell of a cast, a second before it chooses its own.
pub fn asked(seq: i64, kind: &str) -> Value {
    Value::from_json(
        r#"{"target":2147483664,"target_health":0.5,"health":80,"stamina":70,"mana":60,
        "heal_line":0,"in_combat":true,"combat_mode":8,"left_ms":1000,
        "monsters":[{"id":2147483664,"distance":3.14159}],
        "last":{"seq":4,"spell":27,"target":2147483664,"ago_ms":1500,"err":0},
        "pending":{"seq":5,"spell":28,"target":2147483664,"ago_ms":200}}"#,
    )
    .expect("the fixture reads")
    .with("seq", seq)
    .with("kind", kind)
}

fn declined(seq: i64, kind: &str) -> Value {
    Value::map()
        .with("seq", seq)
        .with("kind", kind)
        .with("spell", 0_i64)
}

/// A script whose attack handler is `body`, given `c`.
fn attacker(body: &str) -> Script {
    let mut s = Script::in_world(&format!(
        "ai = require('rynth.ai') print(ai.SetAttackHandler(function(c) {body} end))"
    ));
    s.run(2, 10);
    assert_eq!(s.said(), ["true"]);
    s.host.console.clear();
    s
}

#[test]
fn a_handler_is_told_what_is_asked() {
    let mut s = attacker(
        "print(c.seq, c.kind, c.targetId, c.targetHealth, c.healthPct, c.staminaPct, c.manaPct,\n\
         c.healLine, c.inCombat, c.combatMode)\n\
         print(#c.monsters, c.monsters[1].id, c.monsters[1].distance, c.deadline - c.issuedAt)\n\
         print(c.last.seq, c.last.spell, c.issuedAt - c.last.at, c.last.err)\n\
         print(c.pending.seq, c.pending.spell, c.issuedAt - c.pending.at, clock() >= c.issuedAt)\n\
         sleep(50) return 2, c.monsters[1].id, { area = true, nojudge = false }",
    );
    s.send("rynth.combat", asked(7, "attack"));
    s.send("rynth.combat", asked(8, "heal"));
    s.run(10, 10);
    assert_eq!(
        s.said(),
        [
            "7\tattack\t2147483664\t0.5\t80\t70\t60\t0\ttrue\t8",
            "1\t2147483664\t3.14\t1000",
            "4\t27\t1500\t0",
            "5\t28\t200\ttrue",
        ]
    );
    let answer = Value::map()
        .with("seq", 7_i64)
        .with("kind", "attack")
        .with("spell", 2_i64)
        .with("target", DRUDGE)
        .with("area", true);
    assert_eq!(s.host.replies, [answer]);
    // Before the first cast there is no answer and nothing in flight.
    s.host.console.clear();
    let first = asked(9, "attack")
        .with("last", Value::map().with("seq", 0_i64))
        .with("pending", Value::Nil);
    let mut s = attacker("print(c.last.seq, c.last.spell, c.last.at, c.last.err, c.pending)");
    s.send("rynth.combat", first);
    s.run(2, 10);
    assert_eq!(s.said(), ["0\t0\t0\tnil\tnil"]);
}

#[test]
fn what_a_handler_returns_is_read_as_on_windows() {
    let good = [
        ("nil", "{}"),
        ("false", "{}"),
        ("", "{}"),
        ("2", r#"{"spell":2}"#),
        ("2, 0", r#"{"spell":2}"#),
        (
            "2, game.World[0x50000001]",
            r#"{"spell":2,"target":1342177281}"#,
        ),
        ("2, nil, true", r#"{"spell":2,"area":true}"#),
        ("2, nil, ' NoJudge '", r#"{"spell":2,"nojudge":true}"#),
    ];
    for (what, answer) in good {
        let mut s = attacker(&format!("return {what}"));
        s.send("rynth.combat", asked(1, "attack"));
        s.run(2, 10);
        let Some(Value::Map(got)) = s.host.replies.first() else {
            panic!("{what}: no answer");
        };
        let mut want = Value::from_json(answer).expect("reads");
        if want.get("spell").is_nil() {
            want = want.with("spell", 0_i64);
        }
        let want = want.with("seq", 1_i64).with("kind", "attack");
        assert_eq!(&Value::Map(got.clone()), &want, "{what}: {:?}", s.said());
        assert!(s.said().is_empty(), "{what}: {:?}", s.said());
    }
    let bad = [
        ("'x'", "returned string 'x', expected a spell id (or nil to decline)"),
        ("1.5", "returned number '1.5', expected a spell id (or nil to decline)"),
        ("true", "returned boolean 'true', expected a spell id (or nil to decline)"),
        ("2, 'x'", "returned target string 'x', expected an object id or object (or nil for the request's target)"),
        ("2, nil, 'big'", "returned flag 'big', expected \"area\", \"nojudge\" or a table { area = true, nojudge = true }"),
        ("2, nil, { big = 1 }", "returned flag string 'big', expected the keys area and nojudge"),
        ("2, nil, 5", "returned number flags, expected \"area\", \"nojudge\" or a table { area = true, nojudge = true }"),
    ];
    for (what, why) in bad {
        let mut s = attacker(&format!("return {what}"));
        s.send("rynth.combat", asked(1, "attack"));
        s.run(2, 10);
        assert_eq!(s.host.replies, [declined(1, "attack")], "{what}");
        assert_eq!(
            s.said(),
            [format!(
                "combat attack handler: {why} (declined; 1/3 in a row)"
            )]
        );
    }
}

#[test]
fn three_errors_in_a_row_remove_a_handler() {
    let mut s = attacker("if c.seq ~= 2 then error('no') end");
    for seq in 1..=6 {
        s.send("rynth.combat", asked(seq, "attack"));
        s.run(2, 10);
    }
    let failed = |n: usize| format!("combat attack handler failed (declined; {n}/3 in a row)");
    let removed = "test: the attack handler failed 3 times in a row and was removed; \
                   RynthAi chooses the attack spells again.";
    let said: Vec<_> = s
        .said()
        .into_iter()
        .filter(|l| !l.starts_with("error: "))
        .collect();
    assert_eq!(
        said,
        [&failed(1), &failed(1), &failed(2), &failed(3), removed]
    );
    assert_eq!(s.host.chat, [removed]);
    assert_eq!(s.host.replies.len(), 5, "nobody answers the sixth");
    assert!(s.host.holds.is_empty());
    assert_eq!(s.host.ended.as_deref(), Some("finished"));
}

#[test]
fn a_handler_past_its_deadline_is_stopped() {
    let mut s = attacker("while true do sleep(10) end");
    for seq in 1..=3 {
        s.send("rynth.combat", asked(seq, "attack"));
        s.run(19, 100);
        assert_eq!(s.host.replies.len() as i64, seq - 1);
        s.run(5, 100);
        assert_eq!(s.host.replies.last(), Some(&declined(seq, "attack")));
    }
    assert_eq!(
        s.said()[0],
        "combat attack handler: the handler did not answer within the deadline (declined; 1/3 in a row)"
    );
    assert_eq!(
        s.said()[3],
        "test: the attack handler did not answer within the deadline 3 times in a row and was \
         removed; RynthAi chooses the attack spells again."
    );
    // One that answers late has declined, and the request that came meanwhile is asked next.
    let mut s = attacker("if c.seq == 1 then sleep(1200) end return c.seq");
    s.send("rynth.combat", asked(1, "attack"));
    s.run(10, 100);
    s.send("rynth.combat", asked(2, "attack"));
    s.run(5, 100);
    assert_eq!(
        s.host.replies,
        [
            declined(1, "attack"),
            Value::map()
                .with("seq", 2_i64)
                .with("kind", "attack")
                .with("spell", 2_i64)
        ]
    );
    assert_eq!(
        s.said(),
        ["combat attack handler: the handler answered after the deadline (RynthAi had already chosen) (declined; 1/3 in a row)"]
    );
}

#[test]
fn a_kind_is_one_scripts() {
    let mut host = Host::in_world();
    host.holds.insert("heal".to_owned(), "medic".to_owned());
    let mut s = Script::on(
        host,
        "ai = require('rynth.ai')\n\
         local function hook() local h = ai.CombatHook print(h.Supported, h.AttackOwner, h.HealOwner, h.Claimed) end\n\
         print(ai.SetAttackHandler(function() end))\n\
         print(ai:SetHealHandler(function() end))\n\
         hook()\n\
         print(pcall(ai.SetHealHandler, 5))\n\
         ai.ClearCombatHandlers() hook()",
    );
    s.run(3, 10);
    assert_eq!(
        s.said(),
        [
            "true",
            "false\tthe heal handler is already set by medic",
            "true\ttest\tmedic\ttrue",
            "false\trynth.ai.SetHealHandler(fn) needs a function (or nil to clear it)",
            "true\tnil\tmedic\ttrue",
        ]
    );
    assert_eq!(s.host.ended.as_deref(), Some("finished"));
}

#[test]
fn a_script_the_player_does_not_let_act_holds_nothing() {
    let mut host = Host::in_world();
    host.refuses = Some("not_allowed: this script may not act");
    let mut s = Script::on(
        host,
        "print(require('rynth.ai').SetAttackHandler(function() end))",
    );
    s.run(3, 10);
    assert_eq!(s.said(), ["false\tnot_allowed: this script may not act"]);
    assert_eq!(s.host.takes.len(), 1);
    assert_eq!(s.host.ended.as_deref(), Some("finished"));
}

#[test]
fn a_new_handler_takes_the_request_its_old_one_had() {
    let mut s = attacker("sleep(500) return 1");
    s.send("rynth.combat", asked(3, "attack"));
    s.run(2, 10);
    s.send(
        EXEC,
        Value::map().with("code", "ai.SetAttackHandler(function() return 9 end)"),
    );
    s.run(10, 100);
    let nine = Value::map()
        .with("seq", 3_i64)
        .with("kind", "attack")
        .with("spell", 9_i64);
    assert_eq!(s.host.replies, [nine]);
    // It lets go as it stops.
    s.send(EXEC, Value::map().with("code", "stop()"));
    s.run(2, 10);
    assert!(s.host.holds.is_empty());
}
