//! How a script's asks go when the game, the player or the host is not ready for them.

use pyreal_plugin_api::Value;

use super::host::{Answer, Host, Script, DRUDGE, ME};

fn acts(s: &Script, name: &str) -> usize {
    s.host.acts.iter().filter(|(n, _)| n == name).count()
}

/// Automation and the player's own steps are waited out, within the action's own time.
#[test]
fn an_action_waits_while_something_else_moves_the_character() {
    for why in ["automation_running", "automation_paused", "player_moving"] {
        let mut host = Host::in_world();
        for _ in 0..3 {
            host.answer("act.use", Answer::Fail(why));
        }
        let mut s = Script::on(
            host,
            "local a = await(game.Actions.ObjectUse(0x80000010)) print(a.Success, a.Error)",
        );
        s.run(40, 100);
        assert_eq!(acts(&s, "act.use"), 4, "{why}: {:?}", s.said());
        assert_eq!(s.said(), ["true\tNone"], "{why}");
    }
}

#[test]
fn an_action_that_waits_too_long_times_out() {
    let mut host = Host::in_world();
    for _ in 0..200 {
        host.answer("act.use", Answer::Fail("automation_running"));
    }
    let mut s = Script::on(
        host,
        "local o = ActionOptions.new() o.TimeoutMilliseconds = 2000 o.MaxRetryCount = 0\n\
         local a = await(game.Actions.ObjectUse(0x80000010, o)) print(a.Success, a.Error)",
    );
    s.run(60, 100);
    assert_eq!(s.said(), ["false\tTimedOut"]);
}

/// The host takes a few chat lines at a time; the rest wait their turn, in order.
#[test]
fn chat_lines_wait_in_a_queue() {
    let mut host = Host::in_world();
    host.room = Some(2);
    let mut s = Script::on(
        host,
        "for i = 1, 5 do game.Actions.InvokeChat('line ' .. i) end chat('said')",
    );
    s.run(10, 100);
    assert_eq!(s.host.sent, ["line 1", "line 2"]);
    for _ in 0..3 {
        s.host.room = Some(1);
        s.run(5, 300);
    }
    assert_eq!(
        s.host.sent,
        ["line 1", "line 2", "line 3", "line 4", "line 5"]
    );
    assert_eq!(s.host.chat, ["said"]);
    assert!(s.said().is_empty(), "{:?}", s.said());
}

/// `/ub mexec` is the script's own to run; the other words go to RynthSuite.
#[test]
fn bot_words_go_where_they_belong() {
    let mut s = Script::in_world(
        "command('/ub mexec setvar[x, 1+2]') sleep(200) print(getvar('x'))\n\
         command('/vt start') command('/ub usei Sword on Drudge')",
    );
    s.run(10, 100);
    assert_eq!(s.host.words, ["vt start", "ub usei Sword on Drudge"]);
    assert!(s.host.sent.is_empty());
    assert_eq!(s.said(), ["3"]);
}

/// Setting `Eat` on a line of chat does nothing, as on Windows.
#[test]
fn a_line_of_chat_cannot_be_eaten() {
    let mut s = Script::in_world(
        "game.World.OnChatText.Add(function(e) e.Eat = true print(e.Message) end)\n\
         game.World.OnLocalMessage.Add(function(e) print(e.Message, e.SenderName, e.Eat) end)",
    );
    s.run(2, 100);
    s.send(
        "chat.line",
        Value::map()
            .with("text", "Bob says, \"hi\"")
            .with("type", 2_i64),
    );
    s.run(2, 100);
    assert_eq!(s.said(), ["Bob says, \"hi\"", "hi\tBob\tfalse"]);
}

/// A comparison that says anything at all ends the sort, and one that waits is waited for.
#[test]
fn any_comparison_sorts() {
    let mut s = Script::start(
        r#"
local t = {}
for i = 1, 200 do t[i] = (i * 7919) % 211 end
table.sort(t, function(a, b) return true end)
table.sort(t, function(a, b) return a <= b end)
local ok = true
for i = 2, #t do ok = ok and t[i - 1] <= t[i] end
print(#t, ok)
local u = { 3, 1, 2 }
table.sort(u, function(a, b) sleep(1) return a > b end)
print(u[1], u[2], u[3])
print(pcall(table.sort, { 1, "a" }))
"#,
    );
    s.run(60, 10);
    let said = s.said();
    assert_eq!(said[..2], ["200\ttrue", "3\t2\t1"]);
    assert!(
        said[2].starts_with("false\t") && said[2].contains("compare"),
        "{said:?}"
    );
}

/// The common mistakes fail as RynthLua's own checks have them, and nothing is asked of the game.
#[test]
fn what_cannot_work_fails_at_once() {
    let mut s = Script::in_world(
        r#"
local A = game.Actions
local function try(a) a = await(a) print(a.Success, a.Error) end
try(A.ObjectUse(0x70000000))
try(A.ObjectWield(0x80000003))
try(A.CastSpell(99999, game.CharacterId))
try(A.ObjectSplit(0x80000002, game.CharacterId, 500))
try(A.VendorBuyAll())
"#,
    );
    s.run(60, 100);
    assert_eq!(
        s.said(),
        [
            "false\tInvalidSourceObject",
            "false\tItemAlreadyWielded",
            "false\tYouDontKnowThatSpell",
            "false\tObjectSplitAmountTooBig",
            "false\tVendorNotOpen"
        ]
    );
    assert!(s.host.acts.is_empty(), "{:?}", s.host.acts);
}

#[test]
fn the_rest_of_lua_5_2_a_script_may_use() {
    let mut s = Script::start(
        r#"
;local a = 1;; local b = 2;
do ; end
local function f() ; return a + b ; end ;
for i = 1, 1 do ; ; end
print(f());
x = 5 print(_ENV.x, _ENV == _G) _ENV.y = 6 print(y)
print(os.date("!%Y-%m-%d %H:%M:%S", 0), os.date("!%F %T", 86400), os.date("!%j", 0))
print(os.time({ year = 1970, month = 1, day = 2, hour = 0 }))
local t = { 1; 2; 3 } print(#t)
local e = dynamic.eval("1 + x") print(e)
print(pcall(dynamic.eval, "\27Lua"))
"#,
    );
    s.run(5, 10);
    let said = s.said();
    assert_eq!(
        said[..7],
        [
            "3",
            "5\ttrue",
            "6",
            "1970-01-01 00:00:00\t1970-01-02 00:00:00\t001",
            "86400",
            "3",
            "6"
        ]
    );
    assert!(said[7].starts_with("false\t"), "{said:?}");
    let mut s = Script::start("x = 1\nlocal _ENV = {}");
    s.run(2, 10);
    assert_eq!(
        s.said(),
        ["error: test.lua:2: _ENV can't be replaced; it is the script's globals"]
    );
}

/// `on(name, fn)` hands RynthLua's own arguments for each event.
#[test]
fn the_first_interfaces_events() {
    let mut s = Script::in_world(
        r#"
for _, n in ipairs({ "chat", "target", "ObjectCreated", "objectdeleted", "kill", "damagetaken", "damagedealt" }) do
  on(n, function(...) print(n, ...) end)
end
"#,
    );
    s.run(2, 10);
    let id = |id: u32| Value::map().with("id", id);
    s.send(
        "world.selection_changed",
        id(DRUDGE).with("previous", 0_i64),
    );
    s.send("world.object_created", id(DRUDGE));
    s.send("world.object_removed", id(DRUDGE));
    s.send(
        "combat.damage",
        Value::map()
            .with("side", "taken")
            .with("amount", 12_i64)
            .with("type", "fire")
            .with("critical", false),
    );
    s.run(3, 10);
    assert_eq!(
        s.said(),
        [
            "target\t2147483664\t0",
            "ObjectCreated\t2147483664",
            "objectdeleted\t2147483664",
            "damagetaken\t12\t16\tfalse"
        ]
    );
}

#[test]
fn what_a_script_stores_is_there_for_the_next_run() {
    let source = r#"
local st, fs = require("storage"), require("filesystem").GetData()
print(st.Get("n", 0), (fs.ReadText("log.txt")))
st.Set("n", st.Get("n", 0) + 1) st.Set("t", { a = { 1, 2 } })
fs.WriteText("log.txt", "one") fs.AppendText("log.txt", "two")
"#;
    let mut s = Script::in_world(source);
    s.run(50, 100);
    assert_eq!(s.said()[0], "0\tnil");
    let mut host = Host::in_world();
    host.files = std::mem::take(&mut s.host.files);
    let mut s = Script::on(host, source);
    s.run(5, 100);
    assert_eq!(s.said(), ["1\tonetwo"]);
}

/// A typed line waits for the first turn of each handler, and goes nowhere once one eats it.
#[test]
fn a_typed_line_is_eaten_before_it_is_sent() {
    let mut s = Script::in_world(
        "game.World.OnChatInput.Add(function(e) print(e.Text, e.Eat) e.Eat = e.Text:find('secret') ~= nil end)\n\
         game.World.OnChatInput.Add(function(e) sleep(50) e.Eat = true print('later') end)\n\
         game.RegisterCommand('/mine', function(args) print('mine', args) end)",
    );
    s.run(2, 10);
    let line = |text: &str| Value::map().with("text", text);
    s.send("chat.input", line("my secret"));
    assert_eq!(s.host.eaten, 1);
    assert_eq!(s.said(), ["my secret\tfalse"]);
    s.send("chat.input", line("/hello"));
    assert_eq!(s.host.eaten, 1, "an answer after a wait is too late");
    s.run(10, 10);
    assert_eq!(s.host.eaten, 1);
    s.host.console.clear();
    // The script's own word goes on to its command, and is told of once.
    s.send("chat.input", line("/mine a b"));
    s.send(
        "command",
        Value::map().with("name", "mine").with("args", "a b"),
    );
    s.run(1, 10);
    assert_eq!(s.host.eaten, 1);
    assert_eq!(s.said(), ["/mine a b\ttrue", "mine\ta b"]);
}

#[test]
fn a_trade_is_told_as_the_server_tells_it() {
    let mut s = Script::in_world(
        "for _, n in ipairs({ 'OnStarted', 'OnObjectAdded', 'OnAccepted', 'OnDeclined', 'OnReset',\n\
         'OnFailedToAddObject', 'OnCompleted', 'OnEnded' }) do\n\
         game.Character.Trade[n].Add(function(e)\n\
         local keys, out = {}, {} for k in pairs(e) do keys[#keys + 1] = k end table.sort(keys)\n\
         for _, k in ipairs(keys) do out[#out + 1] = k .. '=' .. (type(e[k]) == 'table' and #e[k] or e[k]) end\n\
         print(n, table.concat(out, ' ')) end) end",
    );
    s.run(2, 10);
    let (me, other) = (i64::from(ME), i64::from(ME) + 1);
    let trade = |mine: &str| {
        Value::from_json(&format!(r#"{{"mine":[{mine}],"theirs":[]}}"#))
            .expect("reads")
            .with("partner", other)
    };
    let told = |what: &str| Value::map().with("what", what);
    s.host.trade = trade("");
    s.send("rynth.trade", told("opened").with("who", other));
    s.host.trade = trade("77");
    s.send(
        "rynth.trade",
        told("added").with("who", me).with("item", 77_i64),
    );
    s.send(
        "rynth.trade",
        told("added").with("who", other).with("item", 78_i64),
    );
    s.send(
        "rynth.trade",
        told("failed").with("item", 79_i64).with("reason", 1300_i64),
    );
    s.send("rynth.trade", told("declined").with("who", other));
    s.send("rynth.trade", told("accepted").with("who", other));
    s.run(2, 10);
    s.send("rynth.trade", told("accepted").with("who", me));
    s.host.trade = trade("");
    s.send(
        "chat.line",
        Value::map()
            .with("text", "Trade Complete!")
            .with("type", 0_i64),
    );
    s.send("rynth.trade", told("reset").with("who", me));
    s.run(2, 10);
    s.host.trade = Value::Nil;
    s.send("rynth.trade", told("ended").with("reason", 0x51_i64));
    s.run(3, 10);
    assert_eq!(
        s.said(),
        [
            "OnStarted\tInitiatorId=1342177282 PartnerId=1342177282",
            "OnObjectAdded\tObjectId=77 Side=1",
            "OnObjectAdded\tObjectId=78 Side=2",
            "OnFailedToAddObject\tObjectId=79 Reason=1300",
            "OnDeclined\tDeclinerId=1342177282",
            "OnAccepted\tAcceptorId=1342177282",
            "OnAccepted\tAcceptorId=1342177281",
            "OnReset\tResetterObjectId=1342177281",
            "OnCompleted\tPartnerId=1342177282 PartnerItemIds=0 YourItemIds=1",
            "OnEnded\tReason=81",
        ]
    );
}
