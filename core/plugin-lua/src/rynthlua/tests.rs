//! A script's threads: pausing, waiting, errors, stopping.

use super::*;
use pyreal_plugin_api::Value;

mod api;
mod behavior;
mod combat;
mod host;
mod safety;
mod windows;

use host::Script;

#[test]
fn a_long_loop_is_paused_and_goes_on_the_next_turn() {
    let mut s = Script::start(
        "local n = 0\nspawn(function() print('beside') end)\nfor i = 1, 200000 do n = n + 1 end\nprint(n)",
    );
    s.tick(1);
    assert!(!s.said().contains(&"200000"), "the loop took one turn");
    s.tick(500);
    assert_eq!(s.said(), ["beside", "200000"]);
    assert_eq!(s.host.ended.as_deref(), Some("finished"));
}

#[test]
fn a_pause_passes_through_a_coroutine_of_the_scripts_own() {
    let mut s = Script::start(
        "local gen = coroutine.wrap(function() for i = 1, 3 do local n = 0 for _ = 1, 50000 do n = n + 1 end \
         coroutine.yield(i) end end)\nprint(gen() + gen() + gen())",
    );
    s.tick(500);
    assert_eq!(s.said(), ["6"]);
}

#[test]
fn an_error_ends_its_own_thread_and_says_where() {
    let mut s = Script::start(
        "spawn(function()\n  local t = nil\n  print(t.x)\nend)\nsleep(0)\nprint('still here')\non('chat', print)",
    );
    s.tick(60);
    assert_eq!(s.said().len(), 2, "{:?}", s.said());
    assert!(
        s.said()[0].starts_with("error: test.lua:3: "),
        "{:?}",
        s.said()
    );
    assert_eq!(s.said()[1], "still here");
    assert_eq!(s.host.ended, None, "a handler keeps it running");
}

#[test]
fn a_call_that_cannot_pause_is_stopped_and_the_script_goes_on() {
    let mut s = Script::start(
        "spawn(function() string.gsub('a', 'a', function() while true do end end) end)\nsleep(0)\nprint('on')",
    );
    s.tick(60);
    let said = s.said();
    assert!(
        said.iter().any(|l| l.contains("without a pause")),
        "{said:?}"
    );
    assert_eq!(said.last(), Some(&"on"));
}

#[test]
fn stop_and_the_scripts_own_end() {
    let mut s = Script::start(
        "game.OnScriptEnd.Add(function() print('bye') end)\nspawn(function() while true do sleep(10) end end)\nsleep(1)\nstop()",
    );
    s.tick(60);
    assert_eq!(s.said(), ["bye"]);
    assert_eq!(s.host.ended.as_deref(), Some("stopped by script"));
    let mut s = Script::start("game.OnScriptEnd.Add(function() print('bye') end)");
    s.tick(3);
    s.send(STOP, Value::Nil);
    assert_eq!(s.said(), ["bye"]);
}

#[test]
fn what_lua_5_2_scripts_expect() {
    let mut s = Script::start(
        "print(string.format('%s %s', nil, true))\nfunction string.shout(s) return s:upper() end\nprint(('hi'):shout())\n\
         counter = 1\nprint(_G.counter, ('abc'):startsWith('ab'))\n\
         for i = 1, 3 do if i == 2 then goto continue end print(i) ::continue:: end\n\
         print((|x, y| x + y)(2, 3))\nprint(require('lib.util').twice(4))\nprint(net)",
    );
    s.tick(20);
    assert_eq!(
        s.said(),
        ["nil true", "HI", "1\ttrue", "1", "3", "5", "8", "nil"]
    );
}

#[test]
fn on_bot_tick_runs_while_the_macro_does() {
    let mut s = Script::start("function OnBotTick() print('tick') end");
    s.tick(3);
    assert_eq!(s.said(), ["tick"], "once in 250 ms");
    assert_eq!(s.host.ended, None);
}

#[test]
fn a_file_that_does_not_compile_says_the_line() {
    let s = Script::start("print('a')\nlocal = 3");
    assert!(
        s.said()[0].starts_with("error: test.lua:2:"),
        "{:?}",
        s.said()
    );
    assert_eq!(s.host.ended.as_deref(), Some("failed to load"));
    let s = Script::start("goto away\n::away::");
    assert!(s.said()[0].contains("goto away"), "{:?}", s.said());
}

#[test]
fn a_nested_short_function_and_a_goto_beside_other_text() {
    let t = |s| translate(s).expect("reads").into_owned();
    assert_eq!(
        t("f(|a| |b| a + b, 1)"),
        "f(function(a) return  function(b) return  a + b end end, 1)"
    );
    assert_eq!(t("x = 'a|b' -- goto x"), "x = 'a|b' -- goto x");
    assert_eq!(t("obj.goto_town()"), "obj.goto_town()");
}

#[test]
fn a_sort_of_long_alike_texts_stops_in_time() {
    let mut s = Script::start_timed(
        "local a = string.rep('x', 8000000)\nlocal two, t = { a .. '1', a .. '2' }, {}\nfor i = 1, 20000 do t[i] = two[i % 2 + 1] end\n\
         spawn(function() table.sort(t) end)\nsleep(0)\nprint('on')",
    );
    let began = std::time::Instant::now();
    s.tick(40);
    assert!(
        began.elapsed() < Duration::from_millis(900),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(s.said().last(), Some(&"on"));
}

#[test]
fn a_hostile_source_is_refused_in_time() {
    for text in [
        "|a|".repeat(150_000),
        "(|a| ".repeat(100_000),
        "f(|a| function() ".repeat(40_000),
        "local a ".repeat(200) + &"(".repeat(500_000),
        "local a = function() ".repeat(40_000),
        "local a = a do ".repeat(60_000),
        "local a = a ".repeat(80_000),
    ] {
        let began = std::time::Instant::now();
        let _ = translate(&text);
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "{:?}",
            began.elapsed()
        );
    }
}

#[test]
fn a_script_that_keeps_getting_stuck_is_stopped() {
    let mut s = Script::start(
        "while true do pcall(string.gsub, 'a', 'a', function() while true do end end) sleep(0) end",
    );
    s.tick(200);
    assert_eq!(
        s.host.ended.as_deref(),
        Some("stopped: it kept running too long without a pause")
    );
}

#[test]
fn threads_have_a_limit() {
    let mut s = Script::start_timed("while true do spawn(function() sleep(1000000) end) end");
    s.tick(100);
    assert!(
        s.said()
            .iter()
            .any(|l| l.contains("too many threads at once")),
        "{:?}",
        s.said()
    );
}

/// A file with hundreds of locals, which MoonSharp takes and Luau does not.
#[test]
fn a_file_may_have_hundreds_of_locals() {
    use std::fmt::Write as _;
    let mut source = String::new();
    for i in 1..=300 {
        let _ = writeln!(source, "local v{i} = {i}");
    }
    source.push_str(
        r#"local a, b = v300, v1
local a = a + 1
local none
local t = { v300 = v299, [v300] = v2, v298; a }
local function fact(n) if n < 2 then return 1 end return n * fact(n - 1) end
local o = { v300 = 5 }
function o:get(v300) return self.v300 + v300 + v299 end
function o.up() v300 = v300 + 1 return v300 end
print(a, b, none, t.v300, t[300], t[1], t[2], fact(5), o:get(1))
print(o.up(), o.up(), v300)
do local v300 = "in" print(v300) end
for v300 = 1, 1 do print(v300) end
for _, v299 in ipairs({ 7 }) do print(v299) end
repeat local v300 = true until v300
local v300 = v300 .. "|"
none = function() return v300, #t, -v299, not a end
print(none())
for i = 1, 3 do if i == 2 then goto continue end print(i, v300) ::continue:: end
local add = |x, y| x + y + v299
print(add(1, 2))
error("here")"#,
    );
    let mut s = Script::start(&source);
    s.tick(3);
    assert_eq!(
        s.said(),
        [
            "301\t1\tnil\t299\t2\t298\t301\t120\t305",
            "301\t302\t302",
            "in",
            "1",
            "7",
            "302|\t2\t-299\tfalse",
            "1\t302|",
            "3\t302|",
            "302",
            "error: test.lua:321: here",
        ]
    );
    // What it cannot read is left for the compiler to say.
    let odd = format!("{source}\nlocal x = = 5");
    assert!(translate(&odd).expect("reads").contains("local v300 = 300"));
}
