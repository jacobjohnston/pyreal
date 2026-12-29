//! The engine against a recording host: the bindings reach the host with the right operations, and
//! the sandbox, the budget and the memory cap hold. Every VM here reads a test clock, never the
//! machine's: an outcome does not depend on how fast or loaded the machine is.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::{
    CallError, Event, HostCalls, Limits, ScriptEngine, ScriptErrorKind, ScriptInstance, Value,
    VmClock,
};

use super::LuauInstance;

/// A ticking clock's step: each interrupt of a VM is ten microseconds of its work.
const TICK: Duration = Duration::from_micros(10);

/// How long the recorder takes answering for object 0xDEAD.
const STALLED: Duration = Duration::from_millis(10);

/// How long the recorder takes answering for object 0xBEEF.
const A_MILLISECOND: Duration = Duration::from_millis(1);

/// A clock that moves on only by `tick` at each reading (a VM reads it once an interrupt, so that
/// is its work) and as far as the host says it took ([`TestClock::advance`]). The default stands
/// still.
#[derive(Debug, Default)]
struct TestClock {
    now: Cell<Duration>,
    tick: Duration,
}

impl TestClock {
    fn ticking() -> Rc<Self> {
        Rc::new(Self {
            now: Cell::default(),
            tick: TICK,
        })
    }

    fn advance(&self, by: Duration) {
        self.now.set(self.now.get() + by);
    }
}

impl VmClock for TestClock {
    fn now(&self) -> Duration {
        let t = self.now.get() + self.tick;
        self.now.set(t);
        t
    }
}

/// A host that answers the few operations the tests need and records every call.
#[derive(Default)]
struct Recorder {
    calls: Vec<(String, Vec<Value>)>,
    console: Vec<String>,
    modules: BTreeMap<String, String>,
    /// How many times a module's source was asked for.
    sources: usize,
    store: BTreeMap<String, Value>,
    next_timer: i64,
    /// The clock of the VMs it answers.
    clock: Rc<TestClock>,
    /// The player's items, by id: each one's name and stack size.
    items: BTreeMap<i64, (&'static str, Option<i64>)>,
    /// The capabilities it says it offers.
    offers: Vec<&'static str>,
    /// What the meta runner's poll is answered with.
    poll: Value,
    /// How far its clock is past 12.5 s.
    later: f64,
}

impl HostCalls for Recorder {
    fn call(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        self.calls.push((op.to_owned(), args.to_vec()));
        match op {
            "task.timer" | "task.soon" => {
                self.next_timer += 1;
                Ok(Value::Int(self.next_timer))
            }
            "store.set" => {
                let key = args
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                self.store
                    .insert(key, args.get(2).cloned().unwrap_or_default());
                Ok(Value::Nil)
            }
            "store.get" => Ok(self
                .store
                .get(args.get(1).and_then(Value::as_str).unwrap_or_default())
                .cloned()
                .unwrap_or_default()),
            "time.clock" => Ok(Value::Num(12.5 + self.later)),
            // A landblock still being read.
            "data.landblock" => Err(CallError::Pending),
            "host.has" => Ok(Value::Bool(
                args.first()
                    .and_then(Value::as_str)
                    .is_some_and(|c| self.offers.contains(&c)),
            )),
            "act.request" if !self.offers.is_empty() => {
                self.next_timer += 1;
                Ok(Value::Int(self.next_timer))
            }
            // Object 0xDEAD: the thread set aside for a while, as the system may do in the middle
            // of an entry.
            "object.exists" if args.first().and_then(Value::as_i64) == Some(0xDEAD) => {
                self.clock.advance(STALLED);
                Ok(Value::Bool(false))
            }
            "object.exists" if args.first().and_then(Value::as_i64) == Some(0xBEEF) => {
                self.clock.advance(A_MILLISECOND);
                Ok(Value::Bool(false))
            }
            "player.get" if args.first().and_then(Value::as_str) == Some("name") => {
                Ok(Value::from("Tester"))
            }
            "inventory.items" => Ok(Value::List(
                self.items.keys().map(|&id| Value::Int(id)).collect(),
            )),
            "object.get" => {
                let item = args.first().and_then(Value::as_i64);
                let item = item.and_then(|id| self.items.get(&id));
                Ok(match (item, args.get(1).and_then(Value::as_str)) {
                    (Some((name, _)), Some("name")) => Value::from(*name),
                    (Some((_, Some(stack))), Some("stack")) => Value::Int(*stack),
                    (Some(_), Some("spells")) => Value::List(vec![Value::Int(2)]),
                    _ => Value::Nil,
                })
            }
            // The two lines a capture's test hears.
            "text.match" => {
                let text = args.get(1).and_then(Value::as_str).unwrap_or_default();
                let words = |l: &[&str]| Value::List(l.iter().map(|w| (*w).into()).collect());
                let found = |groups, named| {
                    Value::map()
                        .with("text", text)
                        .with("groups", groups)
                        .with("named", named)
                };
                let pattern = args.first().and_then(Value::as_str).unwrap_or_default();
                Ok(match text {
                    "Bob says 7" if pattern.contains("says") => {
                        found(words(&["Bob", "7"]), Value::map().with("who", "Bob"))
                    }
                    "go East" if pattern.contains("go") => found(words(&["East"]), Value::map()),
                    _ => Value::Nil,
                })
            }
            "world.find" => Ok(Value::List(Vec::new())),
            "automation.metas_poll" => Ok(self.poll.clone()),
            "automation.running" => Ok(Value::from("running")),
            // A word that keeps a setting on a slow disk.
            "automation.command" => {
                self.clock.advance(STALLED * 6);
                Ok(Value::map().with("ok", true))
            }
            "commands.add" => Err(CallError::Failed(
                "commands.add is not available here".into(),
            )),
            _ => Ok(Value::Nil),
        }
    }

    fn console(&mut self, line: &str) {
        self.console.push(line.to_owned());
    }

    fn module_source(&mut self, name: &str) -> Option<String> {
        self.sources += 1;
        self.modules.get(name).cloned()
    }
}

impl Recorder {
    /// A host whose VMs' clock ticks: an endless loop runs out of its budget.
    fn ticking() -> Self {
        Self {
            clock: TestClock::ticking(),
            ..Self::default()
        }
    }

    fn ops(&self) -> Vec<&str> {
        self.calls.iter().map(|(op, _)| op.as_str()).collect()
    }
}

/// A VM with a budget of `call_budget_ms` an entry, reading `host`'s clock.
fn vm_of(host: &Recorder, call_budget_ms: f64) -> Box<dyn ScriptInstance> {
    let limits = Limits {
        memory_bytes: 8 << 20,
        call_budget_ms,
        // Stopped at the budget itself, so the cases about the stop run in a budget's time.
        stop_ms: 0.0,
        profile: false,
    };
    Box::new(LuauInstance::with_clock(limits, host.clock.clone()).expect("vm"))
}

/// A VM on a clock of its own that stands still: no entry runs out of its budget.
fn vm() -> Box<dyn ScriptInstance> {
    vm_of(&Recorder::default(), 50.0)
}

#[test]
fn a_handler_registered_with_on_hears_its_event_with_the_argument_table() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"on("chat.line", function(e) print("heard", e.text, e.window) end)"#,
    )
    .expect("load");
    assert_eq!(host.ops(), ["events.subscribe"]);
    vm.deliver(
        &mut host,
        &Event::new(
            "chat.line",
            Value::map().with("text", "hello").with("window", 1_i64),
        ),
    )
    .expect("deliver");
    assert_eq!(host.console, ["heard\thello\t1"]);
}

#[test]
fn a_failing_handler_is_reported_with_its_place_and_the_others_still_run() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "on('x', function() error('first') end)\non('x', function() print('second ran') end)",
    )
    .expect("load");
    let err = vm
        .deliver(&mut host, &Event::new("x", Value::map()))
        .expect_err("fails");
    assert_eq!(err.kind, ScriptErrorKind::Runtime);
    assert!(
        err.message.contains("main.lua:1") && err.message.contains("first"),
        "{}",
        err.message
    );
    assert_eq!(host.console, ["second ran"]);
}

#[test]
fn an_endless_loop_is_stopped_by_the_budget_and_the_vm_keeps_working() {
    let mut host = Recorder::ticking();
    let mut vm = vm_of(&host, 50.0);
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "local n = 0\nwhile true do n = n + 1 end",
        )
        .expect_err("stopped");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    // Stopped at the load's deadline (its budgets, 1.25 s), not a stall's allowance past it.
    let deadline = Duration::from_secs_f64(50.0 * super::LOAD_BUDGETS / 1000.0);
    let stopped = host.clock.now.get();
    assert!(
        (deadline..deadline + super::STALL).contains(&stopped),
        "stopped at {stopped:?}"
    );
    // The overrun names where the script was, so its author can find the long work.
    assert!(err.message.contains("main.lua:2"), "{}", err.message);
    // A handler that swallows the error inside its own pcall is still stopped.
    vm.load(
        &mut host,
        "again.lua",
        "on('spin', function() while true do pcall(function() while true do end end) end end)",
    )
    .expect("load");
    let err = vm
        .deliver(&mut host, &Event::new("spin", Value::map()))
        .expect_err("stopped");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    vm.load(&mut host, "after.lua", "print('still here')")
        .expect("usable");
    assert_eq!(host.console, ["still here"]);
}

#[test]
fn time_the_host_spends_answering_is_the_plugins() {
    let mut host = Recorder::default();
    let mut vm = vm_of(&host, 2.0);
    // The recorder takes 10 ms to answer for object 0xDEAD, and the plugin's own work takes no
    // time. A few such calls are past the load's deadline (its budgets, 50 ms) by more than any
    // stall (20 ms): the entry is stopped after the sixth, seventh or eighth, not run on for fifty.
    let err = vm
        .load(
            &mut host,
            "slow.lua",
            "local n = 0 for i = 1, 50 do n = n + 1 local _ = game.world:get(0xDEAD) end print('done', n)",
        )
        .expect_err("over its budget");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    assert!(host.console.is_empty());
    let slow = host
        .calls
        .iter()
        .filter(|(op, _)| op == "object.exists")
        .count();
    assert!((6..=8).contains(&slow), "{slow} slow calls answered");
}

#[test]
fn an_overrun_a_task_catches_is_noted_by_it_and_still_counted() {
    let mut host = Recorder::ticking();
    let mut vm = vm_of(&host, 50.0);
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "task.spawn(function()\n\
             local ok, why = pcall(function() while true do end end)\n\
             print('caught', ok, string.find(tostring(why), 'time budget') ~= nil)\n\
             end)",
        )
        .expect_err("still an overrun");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    assert_eq!(host.console, ["caught\tfalse\ttrue"]);
}

#[test]
fn a_short_entry_the_system_stalls_is_not_over_its_budget() {
    let mut host = Recorder::default();
    let mut vm = vm_of(&host, 2.0);
    vm.load(
        &mut host,
        "stalled.lua",
        "on('stall', function() local n = 0 for i = 1, 100 do n = n + i end local _ = game.world:get(0xDEAD) print('done', n) end)",
    )
    .expect("load");
    // Ten milliseconds pass inside a short entry: well past its 2 ms budget, and still not an
    // overrun, because the entry did almost no work.
    vm.deliver(&mut host, &Event::new("stall", Value::map()))
        .expect("a stalled short entry completes");
    assert_eq!(host.console, ["done\t5050"]);
}

/// Behaviour: none (a unit check of the budget's measure: past the budget is not past the stop).
#[test]
fn an_entry_past_its_budget_runs_on_to_the_stop_and_a_runaway_one_is_stopped_there() {
    let mut host = Recorder::default();
    let limits = Limits {
        memory_bytes: 8 << 20,
        call_budget_ms: 4.0,
        ..Limits::default()
    };
    let mut vm = LuauInstance::with_clock(limits, host.clock.clone()).expect("vm");
    // Each read of 0xDEAD costs ten milliseconds of the host's time, and each loop is work enough
    // to be past the least an overrun needs.
    vm.load(
        &mut host,
        "main.lua",
        "local function heavy(reads)\n\
           local n = 0\n\
           for r = 1, reads do\n\
             for i = 1, 400 do n = n + i end\n\
             local _ = game.world:get(0xDEAD)\n\
           end\n\
           print('done', reads, task.budget_left())\n\
         end\n\
         on('slow', function() heavy(5) end)\n\
         on('runaway', function() heavy(15) end)",
    )
    .expect("load");
    vm.deliver(&mut host, &Event::new("slow", Value::map()))
        .expect("fifty milliseconds is past the budget, short of the stop");
    assert_eq!(host.console, ["done\t5\t0"]);
    let err = vm
        .deliver(&mut host, &Event::new("runaway", Value::map()))
        .expect_err("a hundred and fifty milliseconds is past the stop");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    assert_eq!(host.console.len(), 1, "{:?}", host.console);
}

/// Behaviour: none (a unit check: what the budget's stop cut off is done in the next check).
#[test]
fn a_metas_check_stopped_in_the_middle_goes_on_in_the_next() {
    let mut host = Recorder {
        clock: TestClock::ticking(),
        ..Recorder::default()
    };
    let mut vm = vm_of(&host, 4.0);
    vm.load(
        &mut host,
        "main.lua",
        r#"
local M = require("dereth.meta")
local say = function(t) return M.lua(function() print(t) end) end
local slow = 2
local stall = M.lua(function()
	slow = slow - 1
	while slow >= 0 do end
end)
local m = M.new{ once = true, states = {
	Default = {
		{ M.always(), M.multiple(say("one"), M.multiple(stall, say("two"), stall, say("three")), say("four")) },
		{ M.chat_match("hello"), say("heard") },
		{ M.always(), M.set_state("Next") },
	},
	Next = { { M.always(), say("next") } },
} }
m.chat = { "hello" }
on("chat.line", function() m:check() end)
"#,
    )
    .expect("load");
    let go = Event::new("chat.line", Value::map().with("text", ""));
    vm.deliver(&mut host, &go).expect_err("the stop");
    assert_eq!(host.console, ["one"]);
    vm.deliver(&mut host, &go).expect_err("the stop");
    assert_eq!(host.console, ["one", "two"]);
    vm.deliver(&mut host, &go).expect("the rest");
    assert_eq!(host.console, ["one", "two", "three", "four", "heard"]);
    vm.deliver(&mut host, &go).expect("the next state");
    assert_eq!(host.console.last().map(String::as_str), Some("next"));
}

/// Behaviour: none (a unit check of the budget's measure: the host's work is not the meta's).
#[test]
fn a_metas_words_that_keep_settings_do_not_run_its_runner_out_of_time() {
    let mut host = Recorder {
        clock: TestClock::ticking(),
        ..Recorder::default()
    };
    let mut vm = vm_of(&host, 4.0);
    vm.load(&mut host, "main.lua", "require('pyreal.metas_runner')")
        .expect("load");
    let entry = |kind: &str, data: Value| Value::map().with("kind", kind).with("data", data);
    let word = |i: i64| entry("chat", format!("/ra lootname add Key {i}").into());
    let rule = Value::map()
        .with("state", "Default")
        .with("condition", entry("always", 0.into()))
        .with(
            "action",
            entry("multiple", Value::List((0..5).map(word).collect())),
        );
    let choose = Value::map()
        .with("kind", "choose")
        .with("name", "Words")
        .with("meta", Value::map().with("rules", Value::List(vec![rule])));
    host.poll = Value::map()
        .with("asks", Value::List(vec![choose]))
        .with("on", true);
    let tick = |id: i64| Event::new("task.timer", Value::map().with("id", id));
    for _ in 0..3 {
        for id in 1..=host.next_timer {
            vm.deliver(&mut host, &tick(id)).expect("no overrun");
        }
        host.poll = Value::map().with("on", true);
    }
    let said = host
        .ops()
        .iter()
        .filter(|o| **o == "automation.command")
        .count();
    assert_eq!(said, 5, "{:?}", host.console);
}

/// Behaviour: none (a unit check of a RynthSuite meta's cast; a plugin's is sent as it was).
#[test]
fn a_metas_cast_answers_by_its_engine_and_a_plugins_is_sent_as_it_is() {
    let mut host = Recorder {
        offers: vec!["act"],
        ..Recorder::default()
    };
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
local X = require("dereth.expr")
print("plugin", X.str(X.eval("actiontrycastbyid[2]", X.env())), X.str(X.eval("actiontrycastbyid[0]", X.env())))
local steps = { { answer = 0, wield = 77 }, { answer = 0, stance = true }, { answer = 0 }, { answer = 0, wand = false }, { answer = 1 }, { answer = 2 }, { answer = 1 } }
local env = X.env()
env.meta = { engine = {
	cast = function(spell) return table.remove(steps, 1) end,
	note = function(t) print(t) end,
} }
for i = 1, 6 do print("meta", X.str(X.eval("actiontrycastbyid[2]", env))) end
print("on", X.str(X.eval("actiontrycastbyidontarget[2,99]", env)))
print("no spell", X.str(X.eval("actiontrycastbyid[0]", env)), X.str(X.eval("actiontrycastbyidontarget[2,0]", env)))
"#,
    )
    .expect("load");
    assert_eq!(
        host.console,
        [
            "plugin\tTrue\tFalse",
            "meta\t0",
            "meta\t0",
            "meta\t0",
            "The meta could not cast the spell. Equip a wand, staff or orb, or keep one in your packs.",
            "meta\t0",
            "meta\t1",
            "meta\t2",
            "on\t1",
            "no spell\t2\t2",
        ]
    );
    let sent: Vec<&str> = host
        .calls
        .iter()
        .filter(|(op, _)| op == "act.request")
        .filter_map(|(_, a)| a.first().and_then(Value::as_str))
        .collect();
    assert_eq!(
        sent,
        [
            "magic.cast",
            "items.wield",
            "combat.set_mode",
            "magic.cast",
            "magic.cast"
        ]
    );
}

/// Runs `script` with `m`, a meta of `rules` driving an engine of its own, and `check(chat)`,
/// `advance()` ten seconds. Answers what it printed.
fn driven_meta(rules: &str, script: &str) -> Vec<String> {
    let mut host = Recorder {
        offers: vec!["act"],
        ..Recorder::default()
    };
    let mut vm = vm();
    let main = format!(
        r#"
local M = require("dereth.meta")
local run = "running"
local engine = {{
	rynthsuite = true,
	running = function() return run end,
	command = function(line) print(line) return true end,
	set_option = function(name, value) print("set", name, value) return true end,
}}
local function cond(kind, data) return {{ kind = kind, data = data }} end
local function rule(state, c, a) return {{ state = state, condition = c, action = a }} end
local rules = {{ {rules} }}
local m = M.load_met({{ rules = rules }}, {{ engine = engine }})
local function check(line)
	if line then m.chat, m.chat_types = {{ line }}, {{ 0 }} end
	m:check()
end
{script}
"#
    );
    vm.load(&mut host, "main.lua", &main).expect("load");
    for _ in 0..8 {
        host.later += 10.0;
        vm.deliver(&mut host, &Event::new("test.step", Value::map()))
            .expect("a step");
    }
    host.console
}

/// Behaviour: none (a unit check of a RynthSuite meta's actions; a plugin's captures are its own).
#[test]
fn a_metas_actions_take_what_its_chat_capture_caught() {
    let said = driven_meta(
        r#"
rule("Default", cond("chat_capture", { p = "^(?<who>\\w+) says (\\w+)$" }), cond("multiple", {
	cond("chat", "/vt {1} for {2} in {0} not {3}"),
	cond("chat_expr", { e = "`/vt `+cstr[{1}]" }),
	cond("set_option", { o = "{2}", v = "{1}" }),
})),
rule("Default", cond("always", 0), cond("chat", "/vt plain {1}")),
rule("Default", cond("chat_capture", { p = "^go (\\w+)$" }), cond("call_state", { st = "{1}", ret = "" })),
rule("East", cond("always", 0), cond("chat", "/vt east")),
"#,
        r#"
check("Bob says 7")
check("go East")
check()
"#,
    );
    assert_eq!(
        said,
        [
            "/vt 7 for Bob in Bob says 7 not {3}",
            "/vt 7",
            "set\tBob\t7",
            "/vt plain {1}",
            "/vt east",
        ]
    );
}

/// Behaviour: none (a unit check of a RynthSuite meta; `automation/meta` pins a plugin's).
#[test]
fn a_metas_vendor_closed_holds_once_as_a_vendors_window_closes() {
    let said = driven_meta(
        r#"
rule("Default", cond("vendor_closed", 0), cond("multiple", { cond("chat", "/vt closed"), cond("set_state", "Default") })),
"#,
        r#"
check()
m:start()
on("commerce.vendor_closed", function() print("heard") end)
print("started")
local n = 0
on("test.step", function()
	n = n + 1
	if n == 2 then m.handlers["commerce.vendor_closed"]({}) end
	check()
	print("step", n)
end)
"#,
    );
    assert_eq!(
        said[..5],
        ["started", "step\t1", "/vt closed", "step\t2", "step\t3"]
    );
    assert_eq!(said.iter().filter(|l| *l == "/vt closed").count(), 1);
}

/// Behaviour: none (a unit check of a RynthSuite meta; `automation/meta` pins a plugin's).
#[test]
fn a_metas_persistent_seconds_wait_through_a_call_and_go_on_in_the_same_state() {
    let said = driven_meta(
        r#"
rule("Default", cond("never", 0), cond("none", 0)),
rule("Other", cond("never", 0), cond("none", 0)),
"#,
        r#"
local ctx = function() return { meta = m } end
local n = 0
on("test.step", function()
	n = n + 1
	local before = math.floor(m.since_persist)
	if n == 2 then M.set_state("Default")(ctx()) end
	if n == 3 then M.call_state("Other")(ctx()) end
	if n == 5 then M.return_state()(ctx()) end
	if n == 6 then M.set_state("Other")(ctx()) end
	print(n, m.state, math.floor(n * 10 + 12.5 - m.since_persist))
end)
"#,
    );
    assert_eq!(
        said[..6],
        [
            "1\tDefault\t10",
            "2\tDefault\t20",
            "3\tOther\t0",
            "4\tOther\t10",
            "5\tDefault\t30",
            "6\tOther\t0",
        ]
    );
}

/// Behaviour: none (a unit check of a RynthSuite meta held by its engine).
#[test]
fn a_metas_watchdog_is_cleared_as_automation_starts_again() {
    let said = driven_meta(
        r#"
rule("Default", cond("never", 0), cond("none", 0)),
"#,
        r#"
M.watchdog_set("Default", 5, 5)({ meta = m })
check()
print(m.watchdog ~= nil)
run = "paused"
check()
print(m.watchdog ~= nil)
run = "running"
check()
print(m.watchdog ~= nil)
"#,
    );
    assert_eq!(said, ["true", "true", "false"]);
}

/// Behaviour: none (a unit check of a RynthSuite meta's istrue and isfalse).
#[test]
fn a_metas_istrue_and_isfalse_are_of_one_and_zero_alone() {
    let said = driven_meta(
        r#"
rule("Default", cond("never", 0), cond("none", 0)),
"#,
        r#"
local X = require("dereth.expr")
for _, e in ipairs({ "istrue[1]", "istrue[2]", "istrue[1==1]", "istrue[`a`]", "isfalse[0]", "isfalse[2]", "isfalse[`a`]" }) do
	print(e, X.eval(e, m.env), X.eval(e, X.env()))
end
"#,
    );
    assert_eq!(
        said,
        [
            "istrue[1]\ttrue\ttrue",
            "istrue[2]\tfalse\ttrue",
            "istrue[1==1]\ttrue\ttrue",
            "istrue[`a`]\tfalse\ttrue",
            "isfalse[0]\ttrue\ttrue",
            "isfalse[2]\tfalse\tfalse",
            "isfalse[`a`]\tfalse\tfalse",
        ]
    );
}

/// Behaviour: none (a unit check of the budget's measure; `core/budget-left` pins the call).
#[test]
fn a_plugin_reads_how_much_of_its_entrys_budget_is_left() {
    let mut host = Recorder::default();
    let mut vm = vm_of(&host, 4.0);
    // The clock moves only as the host answers: a millisecond for object 0xBEEF, ten for 0xDEAD.
    vm.load(
        &mut host,
        "main.lua",
        "local function left(what) print(string.format('%s %.3f', what, task.budget_left())) end\n\
         left('load')\n\
         on('look', function()\n\
           left('begins')\n\
           local _ = game.world:get(0xBEEF)\n\
           left('a millisecond on')\n\
           _ = game.world:get(0xDEAD)\n\
           left('past its deadline')\n\
         end)",
    )
    .expect("load");
    for _ in 0..2 {
        vm.deliver(&mut host, &Event::new("look", Value::map()))
            .expect("a short entry, though the host's answers took it past its deadline");
    }
    assert_eq!(
        host.console,
        [
            "load 100.000",
            "begins 4.000",
            "a millisecond on 3.000",
            "past its deadline 0.000",
            "begins 4.000",
            "a millisecond on 3.000",
            "past its deadline 0.000",
        ]
    );
}

/// A built-in that would run for minutes in one step the budget cannot stop is done in steps, or
/// refused, and answers as the built-in does.
#[test]
fn a_long_built_in_is_stopped_by_the_budget_and_answers_as_it_did() {
    let needle = "string.rep('a', 2 ^ 17) .. 'b'";
    // Stopped at the budget itself (a load's 25 milliseconds here), and at a stop past it.
    for (name, call, stop_ms) in [
        ("find", format!("string.find(s, {needle}, 1, true)"), 0.0),
        ("find", format!("s:find({needle})"), 0.0),
        ("split", format!("string.split(s, {needle})"), 0.0),
        ("split", format!("string.split(s, {needle})"), 30.0),
    ] {
        let mut host = Recorder::ticking();
        let limits = Limits {
            memory_bytes: 8 << 20,
            call_budget_ms: 1.0,
            stop_ms,
            profile: false,
        };
        let mut vm = LuauInstance::with_clock(limits, host.clock.clone()).expect("vm");
        let err = vm
            .load(
                &mut host,
                "main.lua",
                &format!("local s = string.rep('a', 2 ^ 20) while true do {call} end"),
            )
            .expect_err("stopped");
        assert_eq!(err.kind, ScriptErrorKind::Budget, "{name}: {}", err.message);
    }
    let mut host = Recorder::default();
    let mut vm = vm();
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "local t = {} table.move(t, 1, 2 ^ 31 - 2, -2 ^ 31 + 1, t)",
        )
        .expect_err("refused");
    assert!(err.message.contains("main.lua:1: too many elements"));
    vm.load(
        &mut host,
        "same.lua",
        "local big = string.rep('abcab', 400000) .. 'XYZ' .. string.rep('q', 200)
         local needle = 'XYZ' .. string.rep('q', 100)
         print(string.find(big, needle, 1, true))
         print(string.find(big, needle))
         print(string.find(big, needle, -203, true))
         print(string.find(big, needle, -100, true))
         print(string.find(big, needle, 2000002, true))
         local parts = string.split(big, needle)
         print(#parts, #parts[1], #parts[2])
         print(string.find('a.b', '.', 1, true), string.find('x1', '%d'), string.find('abc', ''))
         print(table.concat(string.split('a,b,,c'), '|'))
         print(table.concat(table.move({ 1, 2, 3 }, 1, 3, 2), '|'))",
    )
    .expect("runs");
    assert_eq!(
        host.console,
        [
            "2000001\t2000103",
            "2000001\t2000103",
            "2000001\t2000103",
            "nil",
            "nil",
            "2\t2000000\t100",
            "2\t2\t1\t0",
            "a|b||c",
            "1|1|2|3",
        ]
    );
}

/// What a hostile script tries first: code from bytes, files and paths outside its package, the
/// libraries a plugin has not, and changing what the VM shares.
#[test]
fn a_hostile_script_finds_no_way_out_of_the_sandbox() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"for _, name in { "loadstring", "load", "dofile", "loadfile", "package", "io", "ffi", "jit" } do
             assert(_G[name] == nil, name)
           end
           for _, name in { "execute", "remove", "rename", "getenv", "tmpname", "exit", "setlocale" } do
             assert(os[name] == nil, "os." .. name)
           end
           for _, name in { "getregistry", "getupvalue", "setupvalue", "sethook", "getlocal", "setmetatable" } do
             assert(debug[name] == nil, "debug." .. name)
           end
           for _, path in { "/etc/passwd", "../main", "./main", "@self/main", "C:\main", "\\host\main", "file:///main" } do
             assert(not pcall(require, path), path)
           end
           local refused = {
             function() getmetatable("").__index = {} end,
             function() string.rep = nil end,
             function() rawset(string, "x", 1) end,
             function() setmetatable(string, {}) end,
             function() getfenv(require).x = 1 end,
             function() table.insert(math, 1) end,
             function() setmetatable(_G, nil).x = 1 error("own globals") end,
           }
           for i, try in refused do assert(not pcall(try), i) end
           print("contained")"#,
    )
    .expect("runs");
    assert_eq!(host.console, ["contained"]);
}

#[test]
fn allocating_past_the_memory_cap_fails_as_out_of_memory() {
    let mut host = Recorder::default();
    let mut vm = vm();
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "local t = {} for i = 1, 1e8 do t[i] = string.rep('x', 64) .. i end",
        )
        .expect_err("capped");
    assert_eq!(err.kind, ScriptErrorKind::Memory);
    vm.load(&mut host, "after.lua", "print(1 + 1)")
        .expect("usable");
}

#[test]
fn the_sandbox_keeps_libraries_read_only_and_plugins_apart() {
    let mut host = Recorder::default();
    let mut a = vm();
    let mut b = vm();
    assert!(a.load(&mut host, "a.lua", "string.upper = nil").is_err());
    assert!(a.load(&mut host, "a.lua", "game.player = 1").is_err());
    a.load(&mut host, "a.lua", "shared = 'from a'")
        .expect("own global");
    b.load(
        &mut host,
        "b.lua",
        "print(shared, loadstring, io, os.execute)",
    )
    .expect("load");
    assert_eq!(host.console, ["nil\tnil\tnil\tnil"]);
}

/// A module that does not compile is compiled once: `pcall(require, ...)` in a loop is stopped at
/// the entry's budget, not carried past it by each new compile.
#[test]
fn a_module_that_does_not_compile_is_compiled_once() {
    let mut host = Recorder::ticking();
    let body: String = (0..2000).map(|i| format!("local v{i} = {i}\n")).collect();
    host.modules
        .insert("big".into(), format!("{body}local broken = = 1\n"));
    let mut vm = vm_of(&host, 50.0);
    vm.load(
        &mut host,
        "main.lua",
        "on('x', function() while true do pcall(require, 'big') end end)",
    )
    .expect("load");
    let began = host.clock.now.get();
    let err = vm
        .deliver(&mut host, &Event::new("x", Value::map()))
        .expect_err("stopped");
    assert_eq!(err.kind, ScriptErrorKind::Budget);
    let ran = host.clock.now.get() - began;
    assert!(
        ran < Duration::from_millis(50) + super::STALL,
        "ran {ran:?} for a 50 ms budget"
    );
    assert_eq!(host.sources, 1, "the source was asked for again");
}

#[test]
fn require_loads_only_modules_from_the_plugins_own_package_once() {
    let mut host = Recorder::default();
    host.modules.insert(
        "lib.util".into(),
        "print('loading') return { twice = function(x) return x * 2 end }".into(),
    );
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "local u = require('lib.util') local v = require('lib.util') print(u.twice(21), u == v)",
    )
    .expect("load");
    assert_eq!(host.console, ["loading", "42\ttrue"]);
    let err = vm
        .load(&mut host, "main.lua", "require('socket')")
        .expect_err("missing");
    assert!(
        err.message.contains("not in this plugin's package"),
        "{}",
        err.message
    );
}

#[test]
fn timers_run_their_function_and_wake_a_sleeping_task() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "task.after(100, function() print('after') end)\n\
         task.spawn(function() print('before sleep') task.sleep(50) print('woke') end)",
    )
    .expect("load");
    assert_eq!(host.console, ["before sleep"]);
    // Timer 2 is the sleep; timer 1 the `after`.
    vm.deliver(
        &mut host,
        &Event::new("task.timer", Value::map().with("id", 2_i64)),
    )
    .expect("wake");
    vm.deliver(
        &mut host,
        &Event::new("task.timer", Value::map().with("id", 1_i64)),
    )
    .expect("after");
    vm.deliver(
        &mut host,
        &Event::new("task.timer", Value::map().with("id", 1_i64)),
    )
    .expect("once only");
    assert_eq!(host.console, ["before sleep", "woke", "after"]);
}

#[test]
fn values_cross_to_the_host_as_lists_and_maps_and_come_back() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "store.character.log = { 'a', 'b', { n = 3, ok = true } }\n\
         local back = store.character.log\n\
         print(#back, back[3].n, back[3].ok, math.type == nil)",
    )
    .expect("load");
    assert_eq!(
        host.store.get("log"),
        Some(&Value::List(vec![
            Value::from("a"),
            Value::from("b"),
            Value::map().with("n", 3_i64).with("ok", true)
        ]))
    );
    assert_eq!(host.console, ["3\t3\ttrue\ttrue"]);
    assert!(vm
        .load(&mut host, "bad.lua", "store.character.f = print")
        .is_err());
}

/// The tables a value holds, itself included: each one a table of the plugin's copied into the
/// host, the copy's work that grows with a table a point.
fn tables_in(v: &Value) -> usize {
    match v {
        Value::List(l) => 1 + l.iter().map(tables_in).sum::<usize>(),
        Value::Map(m) => 1 + m.values().map(tables_in).sum::<usize>(),
        _ => 0,
    }
}

/// The tables and the numbers the arguments of each `overlay.add` the plugin made held.
fn overlay_adds(host: &Recorder) -> Vec<(usize, usize)> {
    fn numbers_in(v: &Value) -> usize {
        match v {
            Value::List(l) => l.iter().map(numbers_in).sum(),
            Value::Map(m) => m.values().map(numbers_in).sum(),
            Value::Int(_) | Value::Num(_) => 1,
            _ => 0,
        }
    }
    host.calls
        .iter()
        .filter(|(op, _)| op == "overlay.add")
        .map(|(_, args)| {
            (
                args.iter().map(tables_in).sum(),
                args.iter().map(numbers_in).sum(),
            )
        })
        .collect()
}

/// Behaviour: plugins.overlay.a-packed-point-list-reaches-the-host-as-its-lists-not-a-table-a-point
#[test]
fn a_packed_path_of_4096_points_reaches_the_host_as_a_few_lists_not_a_table_a_point() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        local ns, ew, plain = {}, {}, {}
        for i = 1, 4096 do
            ns[i], ew[i] = 42 + i * 1e-5, 33.8
            plain[i] = { ns = ns[i], ew = ew[i] }
        end
        draw.path({ points = { ns = ns, ew = ew }, look = "ribbon" })
        markers.map:add({ points = { ns = ns, ew = ew }, line = true })
        draw.path({ points = plain, look = "ribbon" })
        "#,
    )
    .expect("load");
    let adds = overlay_adds(&host);
    assert_eq!(adds.len(), 3, "{:?}", host.ops());
    // The marker, its points and their two lists: four tables whatever the points, and the 8,192
    // numbers as they are.
    for (tables, numbers) in &adds[..2] {
        assert!(*tables <= 4, "{tables} tables for a packed path");
        assert!(*numbers >= 2 * 4096, "{numbers} numbers");
    }
    // The same path point by point is a table a point.
    assert!(adds[2].0 > 4096, "{} tables for a plain path", adds[2].0);
}

#[test]
fn game_reads_and_the_clock_come_from_the_host() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "print(game.player.name) print(os.clock())",
    )
    .expect("load");
    assert_eq!(host.console, ["Tester", "12.5"]);
}

#[test]
fn a_host_call_that_fails_is_a_lua_error_with_its_reason() {
    let mut host = Recorder::default();
    let mut vm = vm();
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "commands.add('x', 'help', function() end)",
        )
        .expect_err("refused");
    assert_eq!(err.kind, ScriptErrorKind::Runtime);
    assert!(
        err.message.contains("commands.add is not available here"),
        "{}",
        err.message
    );
}

#[test]
fn unload_hands_the_plugins_state_to_the_next_loads_reload_hook() {
    let mut host = Recorder::default();
    let mut old = vm();
    old.load(
        &mut host,
        "main.lua",
        "count = 41 function on_unload() return { count = count + 1 } end",
    )
    .expect("load");
    let state = old
        .deliver(&mut host, &Event::new("plugin.unload", Value::Nil))
        .expect("unload");
    assert_eq!(state, Value::map().with("count", 42_i64));
    let mut new = vm();
    new.load(
        &mut host,
        "main.lua",
        "function on_reload(s) print('resumed at', s.count) end",
    )
    .expect("load");
    new.deliver(&mut host, &Event::new("plugin.reload", state))
        .expect("reload");
    assert_eq!(host.console, ["resumed at\t42"]);
}

#[test]
fn a_profile_counts_entries_host_calls_and_the_lines_that_ran() {
    let mut host = Recorder::ticking();
    let mut vm = LuauInstance::with_clock(
        Limits {
            profile: true,
            call_budget_ms: 1000.0,
            ..Limits::default()
        },
        host.clock.clone(),
    )
    .expect("vm");
    vm.load(
        &mut host,
        "busy.lua",
        "local n = 0\nfor i = 1, 200000 do n = n + i % 7 end\nlocal _ = game.world:get(0xDEAD)\nprint(n)",
    )
    .expect("runs");
    let profile = vm.profile.as_ref().expect("profiling");
    let table = profile.table(std::time::Duration::from_secs(1), 0);
    assert!(table.contains("load"), "{table}");
    assert!(table.contains("object.exists"), "{table}");
    assert!(table.contains("busy.lua:2"), "{table}");
}

#[test]
fn a_player_field_read_twice_in_an_entry_is_asked_of_the_host_once() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "on('look', function() print(game.player.name, game.player.name, game.player.level, game.player.level) end)",
    )
    .expect("load");
    // Nothing of the game is read when the code is loaded: a path such as `game.player.name` is
    // read where it runs, each time (a compiler may otherwise read it once, at load, and keep it).
    assert!(
        host.calls.iter().all(|(op, _)| op != "player.get"),
        "{:?}",
        host.calls
    );
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    let asked = |key: &str| {
        host.calls
            .iter()
            .filter(|(op, args)| {
                op == "player.get" && args.first().and_then(Value::as_str) == Some(key)
            })
            .count()
    };
    // Once an entry each: a field the host answers nil for is not asked again either.
    assert_eq!((asked("name"), asked("level")), (2, 2), "{:?}", host.calls);
    assert_eq!(
        host.console,
        ["Tester\tTester\tnil\tnil", "Tester\tTester\tnil\tnil"]
    );
}

/// Behaviour: none (the profile summary includes spikes even outside the busiest rows).
#[test]
fn the_profile_reports_the_longest_entry_and_host_call_even_if_rare() {
    use std::time::Duration;
    let p = crate::profile::Profile::default();
    p.begin(Duration::ZERO);
    let d = Duration::from_millis(1);
    for i in 0..13 {
        for _ in 0..5 {
            p.host_call(&format!("common{i}"), d, d);
            p.end(&format!("frequent{i}"), d, 0, d);
        }
    }
    p.host_call("nav.walkable", d * 2, d * 2);
    p.end("task.timer", d * 3, 0, d * 3);
    let table = p.table(Duration::from_secs(1), 0);
    let summary = table.lines().next().unwrap();
    assert!(
        summary.contains("longest entry task.timer 3.00 ms"),
        "{table}"
    );
    assert!(
        summary.contains("longest host call nav.walkable 2.00 ms"),
        "{table}"
    );
    assert!(!table
        .lines()
        .skip(1)
        .any(|l| l.contains("task.timer") || l.contains("nav.walkable")));
}

/// Behaviour: none (a unit check of the bindings' cost: the game is the frame's for an entry).
#[test]
fn a_macros_item_counts_ask_the_host_for_the_inventory_and_each_items_name_once_an_entry() {
    let mut host = Recorder {
        items: BTreeMap::from([
            (0x101, ("Mana Stone", Some(2))),
            (0x102, ("Healing Kit", None)),
            (0x103, ("Mana Stone", Some(3))),
        ]),
        ..Recorder::default()
    };
    let mut vm = vm();
    // Three checks an entry, each going over the whole inventory, as an automation macro's do.
    vm.load(
        &mut host,
        "main.lua",
        r#"
        local function count(name)
            local n = 0
            for _, it in ipairs(game.inventory.items()) do
                if it.name == name then n = n + (it.stack or 1) end
            end
            return n
        end
        on('look', function()
            if count("Mana Stone") >= 5 then print("stones") end
            if count("Healing Kit") <= 1 then print("few kits") end
            if count("Mana Stone") >= 5 then print("stones again") end
            print("checked")
        end)
        "#,
    )
    .expect("load");
    let asked = |host: &Recorder, op: &str, item: i64, field: Option<&str>| {
        host.calls
            .iter()
            .filter(|(o, args)| {
                o == op
                    && (op == "inventory.items"
                        || (args.first().and_then(Value::as_i64) == Some(item)
                            && args.get(1).and_then(Value::as_str) == field))
            })
            .count()
    };
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    assert_eq!(
        host.console,
        ["stones", "few kits", "stones again", "checked"]
    );
    // A stone is spent and two kits arrive between the checks: the next entry reads them anew.
    host.items.insert(0x103, ("Mana Stone", Some(2)));
    host.items.insert(0x104, ("Healing Kit", Some(2)));
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    assert_eq!(host.console[4..], ["checked"]);
    // One list and one read of each item's name an entry.
    assert_eq!(
        asked(&host, "inventory.items", 0, None),
        2,
        "{:?}",
        host.calls
    );
    for (item, entries) in [(0x101, 2), (0x102, 2), (0x103, 2), (0x104, 1)] {
        assert_eq!(
            asked(&host, "object.get", item, Some("name")),
            entries,
            "{item:#x}: {:?}",
            host.calls
        );
    }
}

/// Behaviour: none (a unit check of the bindings' cost: the game is the frame's for an entry).
#[test]
fn each_call_for_the_items_is_a_list_of_its_own_of_the_entrys_handles() {
    let mut host = Recorder {
        items: BTreeMap::from([(0x101, ("Mana Stone", Some(2))), (0x102, ("Apple", None))]),
        ..Recorder::default()
    };
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        on('look', function()
            local a, b = game.inventory.items(), game.inventory.items()
            table.remove(a, 1)
            print(#a, #b, rawequal(a, b), rawequal(a[1], b[2]), b[1].name)
        end)
        "#,
    )
    .expect("load");
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    // What the plugin does to one list leaves the next as the host answered it.
    assert_eq!(host.console, ["1\t2\tfalse\ttrue\tMana Stone"]);
}

/// Behaviour: none (a unit check of the bindings' cost: the game is the frame's for an entry).
#[test]
fn an_objects_field_read_twice_in_an_entry_is_asked_once_unless_it_is_a_table() {
    let mut host = Recorder {
        items: BTreeMap::from([(0x101, ("Mana Stone", Some(2)))]),
        ..Recorder::default()
    };
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        on('look', function()
            local it = game.inventory.items()[1]
            local a, b = it.spells, it.spells
            table.insert(a, 99)
            print(it.name, it.name, it.burden, it.burden, rawequal(a, b), #b)
        end)
        "#,
    )
    .expect("load");
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("delivered");
    // A table read again is a new one, untouched by what the plugin did to the first; a field the
    // host answers nil for is not asked again either.
    assert_eq!(host.console, ["Mana Stone\tMana Stone\tnil\tnil\tfalse\t1"]);
    let asked = |field: &str| {
        host.calls
            .iter()
            .filter(|(op, args)| {
                op == "object.get" && args.get(1).and_then(Value::as_str) == Some(field)
            })
            .count()
    };
    assert_eq!(
        (asked("name"), asked("burden"), asked("spells")),
        (1, 1, 2),
        "{:?}",
        host.calls
    );
}

#[test]
fn a_value_that_shares_its_parts_is_counted_for_each_and_one_too_large_is_refused() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        local t = "x"
        for i = 1, 19 do t = { t, t } end
        local ok, err = pcall(function() store.global.k = t end)
        print("shared parts", ok, string.find(tostring(err), "too large", 1, true) ~= nil)
        local c = {}
        c.me = c
        ok, err = pcall(function() store.global.k = c end)
        print("itself", ok, string.find(tostring(err), "holds itself", 1, true) ~= nil)
        local s = { 1, 2, 3 }
        print("twice", (pcall(function() store.global.k = { a = s, b = s } end)))
        print(string.rep("y", 1048576))
        "#,
    )
    .expect("load");
    assert_eq!(
        host.console[..3],
        [
            "shared parts\tfalse\ttrue",
            "itself\tfalse\ttrue",
            "twice\ttrue"
        ]
    );
    assert_eq!(
        host.store.get("k"),
        Some(
            &Value::map()
                .with(
                    "a",
                    Value::List(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
                )
                .with(
                    "b",
                    Value::List(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
                )
        )
    );
    assert!(
        host.console[3].len() <= pyreal_plugin_api::engine::CONSOLE_LINE_BYTES,
        "a console line is cut: {} bytes",
        host.console[3].len()
    );
}

#[test]
fn a_script_is_compiled_without_running_and_a_syntax_error_names_its_line() {
    assert_eq!(
        super::compile_check("main", b"error('runs only when loaded')"),
        Ok(())
    );
    let e = super::compile_check("lib/util", b"local x = 1\nif x then\n").unwrap_err();
    assert!(e.contains("lib/util:3"), "{e}");
}

/// A plugin's `buffer` crosses to the host as bytes, and bytes back as a buffer; a buffer inside a
/// table is refused (bytes are only ever an argument of their own), and so is one past the bytes'
/// bound.
#[test]
fn a_buffer_crosses_as_bytes_only_as_an_argument_of_its_own() {
    let lua = mlua::Lua::new();
    let b = lua.create_buffer([1u8, 2, 250]).unwrap();
    assert_eq!(
        super::to_value(&mlua::Value::Buffer(b.clone()), 0).unwrap(),
        Value::Bytes(vec![1, 2, 250])
    );
    let t = lua.create_table().unwrap();
    t.raw_set(1, b).unwrap();
    let err = super::to_value(&mlua::Value::Table(t), 0).unwrap_err();
    assert!(err.to_string().contains("argument of its own"), "{err}");
    let big = lua
        .create_buffer_with_capacity(pyreal_plugin_api::engine::BYTES_MAX + 1)
        .unwrap();
    let err = super::to_value(&mlua::Value::Buffer(big), 0).unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");

    let back = super::from_value(&lua, &Value::Bytes(vec![7, 0, 9]), 0).unwrap();
    let mlua::Value::Buffer(back) = back else {
        panic!("not a buffer: {back:?}");
    };
    assert_eq!(back.to_vec(), [7, 0, 9]);
}

/// Behaviour: none (the generated Luau definitions are Luau a language server reads: each
/// declaration's type and each type alias parses as Luau, so a typed handler is offered as
/// written).
#[test]
fn the_luau_definitions_parse_as_luau_types() {
    use pyreal_plugin_api::{schema, Game};
    for game in Game::ALL {
        let defs = schema::luau_definitions(game);
        // A definitions file's `declare name: T` is `type T` in plain Luau.
        let chunk: String = defs
            .lines()
            .map(|l| match l.strip_prefix("declare ") {
                Some(rest) => {
                    let (name, ty) = rest.split_once(':').expect("declare name: type");
                    format!("type Declared_{name} ={ty}\n")
                }
                None => format!("{l}\n"),
            })
            .collect();
        let lua = mlua::Lua::new();
        if let Err(e) = lua.load(&chunk).set_name(game.name()).into_function() {
            panic!("{}'s Luau definitions do not parse: {e}", game.title());
        }
    }
    let dereth = schema::luau_definitions(Game::Dereth);
    assert!(dereth.contains("type ChatLineEvent = { line: number,"));
    assert!(dereth.contains("((name: \"chat.line\", fn: (event: ChatLineEvent) -> ...any)"));
    // Auberean's events are its own: its `chat.line` is the text, its kind and the object it is
    // about, by its id as text.
    let auberean = schema::luau_definitions(Game::Auberean);
    assert!(
        auberean.contains("type ChatLineEvent = { text: string, kind: number, about: string? }")
    );
    assert!(auberean.contains("((name: \"notice.store\", fn: (event: NoticeStoreEvent) -> ...any)"));
    assert!(!auberean.contains("declare messages:"));
    // What a function answers, where the schema declares it.
    assert!(
        dereth.contains("type VendorInfoResult = { id: number, name: string?, buy_rate: number,")
    );
    assert!(dereth.contains("\tinfo: () -> VendorInfoResult,"));
    assert!(dereth.contains("\tfind: (name: string) -> { Spell },"));
    assert!(!schema::luau_definitions(Game::Auberean).contains("VendorRow"));
}

/// What copying `v` comes to, an error by its words, for comparing two copies.
fn copied(out: mlua::Result<Value>) -> Result<Value, String> {
    out.map_err(|e| e.to_string())
}

/// Behaviour: none (a unit check of the copy into the host: one pass over each table gives the
/// value, the bounds and the errors the copy in two passes gives).
#[test]
fn a_table_copied_in_one_pass_is_what_two_passes_make_of_it() {
    let lua = mlua::Lua::new();
    let cases: mlua::Table = lua
        .load(
            r#"
            local cases = {}
            local function case(name, v) cases[#cases + 1] = { name = name, v = v } end
            case("empty", {})
            case("a list", { 1, 2.5, "three", true })
            case("a map", { a = 1, b = "x", c = false })
            case("a list and a key", { 1, 2, x = 3 })
            case("nested", { a = { 1, { b = { 2, 3 } } }, { c = 4 }, { {}, { {} } } })
            local back = {}
            for i = 64, 1, -1 do back[i] = i * 2 end
            case("a list set from its end", back)
            local removed = { 1, 2, 3, 4, 5, 6, 7, 8 }
            table.remove(removed, 1)
            table.remove(removed, 3)
            case("a list after table.remove", removed)
            local holed = { 1, 2, 3 }
            holed[2] = nil
            holed.x = 5
            case("a list with a hole and a key", holed)
            -- As many entries as its length, not all at 1..n: two passes copy t[1..n] alone.
            case("a hole and a key, as long as its entries", { 1, nil, 3, x = 5 })
            case("two holes and two keys", { 1, nil, nil, 4, x = 1, y = 2 })
            local gap = { 1, 2, 3, 4 }
            gap[4] = nil
            gap[6] = 6
            case("a list and a key past its end", gap)
            case("sparse", { [1] = "a", [3] = "c" })
            case("from two", { [2] = "b", [3] = "c" })
            case("zero and below", { [0] = "z", [-1] = "m", [1] = "a" })
            case("fractional keys", { [1.5] = "x", [2] = "y" })
            case("large number keys", { [2 ^ 53] = 1, [2 ^ 60] = 2, [1e300] = 3 })
            case("a number key and its text", { [1] = "n", ["1"] = "s", [2] = "m" })
            case("a boolean key", { [true] = 1 })
            case("a table key", { [{}] = 1 })
            case("a boolean key in a list", { 1, 2, [false] = 3 })
            local cycle = { 1 }
            cycle[2] = { cycle }
            case("a table that holds itself", cycle)
            local shared = { 1, 2 }
            case("shared parts", { a = shared, b = shared, shared })
            local deep, d = {}, nil
            d = deep
            for _ = 1, 70 do d.next = {} d = d.next end
            case("too deep", deep)
            local fits = {}
            d = fits
            for _ = 1, 60 do d.next = { 1 } d = d.next end
            case("deep", fits)
            case("a function", { f = print })
            case("a function past a list's end", { 1, 2, [4] = print })
            -- The table is one value, and each entry one more.
            local over, under = {}, {}
            for i = 1, 262144 do over[i] = true end
            for i = 1, 262143 do under[i] = true end
            case("one value too many", over)
            case("as many values as fit", under)
            -- A keyed entry is one value too: its key counts its bytes alone.
            local keyed, fits_keyed = {}, {}
            for i = 1, 262144 do keyed["k" .. i] = i end
            for i = 1, 262143 do fits_keyed["k" .. i] = i end
            case("too many keyed values", keyed)
            case("as many keyed values as fit", fits_keyed)
            -- The table's 16 bytes, the text and "y".
            case("one byte too many", { string.rep("x", 16 * 1024 * 1024 - 16), "y" })
            case("as many bytes as fit", { string.rep("x", 16 * 1024 * 1024 - 17), "y" })
            return { cases = cases, from_its_end = #back }
            "#,
        )
        .eval()
        .expect("the cases");
    assert_eq!(cases.get::<usize>("from_its_end").unwrap(), 64);
    let (mut one_pass, mut outcomes) = (Vec::new(), Vec::new());
    for case in cases
        .get::<mlua::Table>("cases")
        .unwrap()
        .sequence_values::<mlua::Table>()
    {
        let case = case.unwrap();
        let name: String = case.get("name").unwrap();
        let v: mlua::Value = case.get("v").unwrap();
        let two = copied(
            super::Copy {
                in_two: true,
                ..super::Copy::default()
            }
            .value(&v, 0),
        );
        assert_eq!(copied(super::to_value(&v, 0)), two, "{name}");
        outcomes.push((name.clone(), two.clone()));
        // What one pass alone makes of it, where it makes anything.
        if let Ok(one) = super::Copy::default().value(&v, 0) {
            assert_eq!(Ok(one), two, "{name} in one pass");
            one_pass.push(name);
        }
    }
    assert_eq!(
        one_pass,
        [
            "empty",
            "a list",
            "a map",
            "a list and a key",
            "nested",
            "a list set from its end",
            "a list after table.remove",
            "a list with a hole and a key",
            "a list and a key past its end",
            "sparse",
            "from two",
            "zero and below",
            "fractional keys",
            "large number keys",
            "a number key and its text",
            "shared parts",
            "deep",
            "as many values as fit",
            "as many keyed values as fit",
            "as many bytes as fit",
        ],
        "the cases one pass copies alone"
    );
    // What two passes make of the tables one pass hands back, and the errors.
    let outcome = |name: &str| {
        outcomes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, o)| o.clone())
            .expect(name)
    };
    assert_eq!(
        outcome("a hole and a key, as long as its entries"),
        Ok(Value::List(vec![Value::Int(1), Value::Nil, Value::Int(3)]))
    );
    assert_eq!(
        outcome("a list set from its end"),
        Ok(Value::List((1..=64).map(|i| Value::Int(i * 2)).collect()))
    );
    let error = |name: &str| outcome(name).expect_err(name);
    for (name, words) in [
        ("a boolean key", "only string and number keys"),
        ("a table that holds itself", "holds itself"),
        ("too deep", "nested too deeply"),
        ("a function", "cannot be passed to the host"),
        ("one value too many", "too large"),
        ("too many keyed values", "too large"),
        ("one byte too many", "too large"),
    ] {
        assert!(error(name).contains(words), "{name}: {}", error(name));
    }
}

/// Behaviour: none (a unit check of the copy's bound: a table is one value and each of its entries
/// one more, a key none).
#[test]
fn a_map_of_as_many_entries_as_fit_is_handed_over_and_one_more_is_refused() {
    use pyreal_plugin_api::engine::COPY_NODES;
    let lua = mlua::Lua::new();
    let map = |n: usize| -> mlua::Value {
        lua.load(format!(
            "local t = {{}} for i = 1, {n} do t['k' .. i] = true end return t"
        ))
        .eval()
        .expect("a map")
    };
    let most = COPY_NODES - 1;
    let fits = super::to_value(&map(most), 0).expect("as many entries as fit");
    assert_eq!(
        fits.as_map().map(std::collections::BTreeMap::len),
        Some(most)
    );
    let refused = super::to_value(&map(most + 1), 0)
        .expect_err("one entry more")
        .to_string();
    assert!(
        refused
            .contains("a value too large to hand to the host (more than 262144 values or 16 MiB)"),
        "{refused}"
    );
    // The same holds in two passes.
    let mut two = super::Copy {
        in_two: true,
        ..super::Copy::default()
    };
    assert!(two.value(&map(most + 1), 0).is_err());
}

/// Behaviour: none (a unit check of the copy into the host: a number key that is not a whole number
/// is written as the shortest decimal that reads back the same, in exponent form outside 1e-4 to
/// 1e16, with `.0` past 2^53).
#[test]
fn a_number_key_is_written_as_the_shortest_decimal_that_reads_back_the_same() {
    let lua = mlua::Lua::new();
    let v: mlua::Value = lua
        .load("return { [1.5] = 1, [1e-5] = 2, [1e300] = 3, [2^53 + 2] = 4, [math.huge] = 5, [-math.huge] = 6, [0.1] = 7 }")
        .eval()
        .expect("a table");
    for copy in [
        super::Copy::default(),
        super::Copy {
            in_two: true,
            ..super::Copy::default()
        },
    ] {
        let mut copy = copy;
        let out = copy.value(&v, 0).expect("copied");
        let keys: Vec<&str> = out
            .as_map()
            .expect("a map")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "-inf",
                "0.1",
                "1.5",
                "1e-5",
                "1e300",
                "9007199254740994.0",
                "inf"
            ]
        );
    }
}

/// Behaviour: none (a unit check of the host call: an operation whose answer is still being read
/// answers nil and `pending`, and the plugin meets no error).
#[test]
fn an_answer_still_being_read_is_nil_and_pending_and_no_error() {
    let mut host = Recorder::default();
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        "print(select('#', game.data.landblock(0xA9B4)), game.data.landblock(0xA9B4))",
    )
    .expect("loads, the pending answer no error");
    assert_eq!(host.console, ["2\tnil\tpending"]);
}

/// Behaviour: none (a unit check of the copy into the host: a list's entries read in any order are
/// each put at their own place).
#[test]
fn a_lists_entries_read_out_of_order_are_each_put_at_their_own_place() {
    use super::{assembled, Key};
    let at = |i: usize| (Key::At(i), Value::Int(i64::try_from(i).unwrap() * 10));
    // Luau reads a list's places in order however it was built; a table read otherwise is still
    // the same list.
    assert_eq!(
        assembled(4, vec![at(3), at(1), at(4), at(2)]),
        Value::List(vec![
            Value::Int(10),
            Value::Int(20),
            Value::Int(30),
            Value::Int(40)
        ])
    );
    assert_eq!(
        assembled(2, vec![at(2), (Key::Text("x".into()), Value::Bool(true))]),
        Value::map().with("2", 20_i64).with("x", true)
    );
    assert_eq!(
        assembled(1, vec![at(1), (Key::Text("1".into()), Value::Bool(true))]),
        Value::map().with("1", true),
        "a later entry of the same text replaces an earlier one"
    );
    assert_eq!(assembled(0, Vec::new()), Value::List(Vec::new()));
}

/// Behaviour: plugins.nav.a-routes-stretch-reaches-the-host-packed-not-a-table-a-place
#[test]
fn a_routes_stretch_of_places_reaches_the_host_as_a_few_lists_not_a_table_a_place() {
    let mut host = Recorder {
        offers: vec!["nav.journey", "nav.moveto"],
        ..Recorder::default()
    };
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        local nav = require("dereth.nav")
        local places = {}
        for i = 1, 600 do
            places[i] = { ns = 42 + i * 1e-4, ew = 33.8, z = i % 3 }
        end
        task.spawn(function()
            nav.route(places, "once"):walk({ straight = true })
        end)
        "#,
    )
    .expect("load");
    let moves: Vec<&Value> = host
        .calls
        .iter()
        .filter(|(op, args)| {
            op == "act.request" && args.first().and_then(Value::as_str) == Some("nav.move_along")
        })
        .map(|(_, args)| &args[1])
        .collect();
    assert_eq!(moves.len(), 1, "{:?}", host.ops());
    // The request, its places and their three lists, whatever the stretch's length.
    assert!(tables_in(moves[0]) <= 5, "{} tables", tables_in(moves[0]));
    let points = moves[0].get("points");
    let list = |f: &str| points.get(f).as_list().map(<[Value]>::to_vec).expect(f);
    let (ns, ew, z) = (list("ns"), list("ew"), list("z"));
    assert_eq!((ns.len(), ew.len(), z.len()), (256, 256, 256));
    for i in 0..256 {
        let n = f64::from(u32::try_from(i + 1).unwrap());
        assert!((ns[i].as_f64().unwrap() - (42.0 + n * 1e-4)).abs() < 1e-12);
        assert_eq!(ew[i].as_f64(), Some(33.8));
        assert_eq!(
            z[i].as_f64(),
            Some(f64::from(u32::try_from((i + 1) % 3).unwrap()))
        );
    }
}

/// Behaviour: none (a unit check of the routes' cost: places of two forms go to the host as they
/// are, as one form would read some of them otherwise).
#[test]
fn a_routes_stretch_of_places_of_two_forms_reaches_the_host_as_a_list() {
    let mut host = Recorder {
        offers: vec!["nav.journey", "nav.moveto"],
        ..Recorder::default()
    };
    let mut vm = vm();
    vm.load(
        &mut host,
        "main.lua",
        r#"
        local nav = require("dereth.nav")
        local places = { { ns = 42.1, ew = 33.8 }, { cell = 0xA9B40021, x = 10, y = 20, z = 0 } }
        task.spawn(function()
            nav.route(places, "once"):walk({ straight = true })
        end)
        "#,
    )
    .expect("load");
    let points = host
        .calls
        .iter()
        .find(|(op, _)| op == "act.request")
        .map(|(_, args)| args[1].get("points").clone())
        .expect("a move along");
    assert_eq!(
        points,
        Value::List(vec![
            Value::map().with("ns", 42.1).with("ew", 33.8),
            Value::map()
                .with("cell", 0xA9B4_0021_i64)
                .with("x", 10_i64)
                .with("y", 20_i64)
                .with("z", 0_i64),
        ])
    );
}

/// Behaviour: none (unit check of cooperative scheduling on the VM clock).
#[test]
fn a_checkpoint_defers_only_a_spawned_task_that_spent_its_slice() {
    let mut host = Recorder::default();
    let mut vm = vm_of(&host, 4.0);
    vm.load(
        &mut host,
        "main.lua",
        "on('look', function()
            task.spawn(function()
                task.checkpoint()
                print('fresh')
                local _ = game.world:get(0xBEEF)
                task.checkpoint()
                print('continued')
            end)
            task.checkpoint()
            print('handler')
        end)",
    )
    .expect("load");
    vm.deliver(&mut host, &Event::new("look", Value::map()))
        .expect("handler");
    assert_eq!(host.console, ["fresh", "handler"]);
    assert_eq!(host.next_timer, 1);
    assert!(host.calls.iter().any(|(op, _)| op == "task.soon"));
    vm.deliver(
        &mut host,
        &Event::new("task.timer", Value::map().with("id", 1_i64)),
    )
    .expect("continuation");
    assert_eq!(host.console, ["fresh", "handler", "continued"]);
}

/// A script that runs out of memory leaves no room for the error's own text, which came as "<nil>".
#[test]
fn running_out_of_memory_always_says_so() {
    // Where the memory runs out moves with the room there is.
    for step in 0..12 {
        let mut host = Recorder::default();
        let limits = Limits {
            memory_bytes: (4 << 20) + step * 1111,
            call_budget_ms: 50.0,
            stop_ms: 0.0,
            profile: false,
        };
        let mut vm = LuauInstance::with_clock(limits, host.clock.clone()).expect("vm");
        let ended = vm.load(
            &mut host,
            "main.lua",
            "print(pcall(require('dereth.expr').eval, \
             'setvar[x,`exec[getvar[x]]`]; exec[getvar[x]]'))",
        );
        match ended {
            Err(e) => {
                assert_eq!(e.kind, ScriptErrorKind::Memory, "{}", e.message);
                assert!(e.message.contains("not enough memory"), "{}", e.message);
            }
            Ok(()) => assert!(host.console[0].starts_with("false\t"), "{:?}", host.console),
        }
    }
}

/// A script that raises nil itself did not run out of memory.
#[test]
fn an_error_without_a_text_is_not_taken_for_memory() {
    let mut host = Recorder::default();
    let mut vm = LuauInstance::with_clock(Limits::default(), host.clock.clone()).expect("vm");
    let e = vm
        .load(&mut host, "main.lua", "error(nil)")
        .expect_err("raised");
    assert_eq!(e.kind, ScriptErrorKind::Runtime, "{}", e.message);
}

/// Behaviour: none (a unit check of a RynthSuite meta; `automation/meta` pins a plugin's).
#[test]
fn a_meta_hears_the_line_that_led_to_its_state_and_a_rule_fires_on_a_line_once() {
    let said = driven_meta(
        r#"
rule("Default", cond("chat_match", "^go"), cond("set_state", "Next")),
rule("Next", cond("chat_match", "^go.*East$"), cond("multiple", { cond("chat", "/vt heard"), cond("set_state", "Next") })),
"#,
        r#"
check("go East")
check()
check()
check("go East")
local n = 0
on("test.step", function()
	n = n + 1
	if n == 1 then
		m:set_state("Default")
		check("go East")
		print("later")
	elseif n == 2 then
		check()
	end
end)
"#,
    );
    assert_eq!(said, ["/vt heard", "/vt heard", "later"]);
}

/// Behaviour: none (a unit check of RynthSuite metas' expressions; a plugin's keep their own).
#[test]
fn a_metas_text_is_compared_in_any_case_and_its_lists_sort_as_rynthai_sorts() {
    let said = driven_meta(
        r#"
rule("Default", cond("always", 0), cond("none", 0)),
"#,
        r#"
local X = require("dereth.expr")
local plain = X.new_env and X.new_env() or {}
for _, text in ipairs({
	"`Olthoi`==`olthoi`",
	"`Olthoi`!=`olthoi`",
	"listcontains[listcreate[`A`],`a`]",
	"listindexof[listcreate[`x`,`A`],`a`]",
	"listsort[listcreate[10,9,2]]",
	"listsort[listcreate[1,3,2],`$1>$2`]",
}) do
	print(X.str(X.compile(text)(m.env)))
end
print(X.str(X.eval("`Olthoi`==`olthoi`", plain)), X.str(X.eval("listsort[listcreate[10,9,2]]", plain)))
"#,
    );
    assert_eq!(
        said,
        [
            "True",
            "False",
            "True",
            "1",
            "[10,2,9]",
            "[1,2,3]",
            "False\t[2,9,10]"
        ]
    );
}

/// Behaviour: none (a unit check of a RynthSuite meta; a plugin's far-from-a-route holds).
#[test]
fn a_meta_with_no_route_is_not_far_from_one() {
    let said = driven_meta(
        r#"
rule("Default", cond("route_distance_ge", 5), cond("chat", "/vt far")),
rule("Default", cond("always", 0), cond("chat", "/vt here")),
"#,
        r#"
engine.route_distance = function() return nil end
check()
"#,
    );
    assert_eq!(said, ["/vt here"]);
}

/// A sort of long texts alike to their ends is stopped by the budget too, and sorts as it did.
#[test]
fn a_sort_of_long_texts_is_stopped_by_the_budget_and_sorts_as_it_did() {
    let limits = Limits {
        stop_ms: 50.0,
        ..Limits::default()
    };
    let mut host = Recorder::default();
    let mut vm = crate::LuauEngine.instantiate(limits).expect("vm");
    let began = std::time::Instant::now();
    let err = vm
        .load(
            &mut host,
            "main.lua",
            "local a = string.rep('x', 8000000) local two, t = { a .. '1', a .. '2' }, {}
             for i = 1, 20000 do t[i] = two[i % 2 + 1] end table.sort(t)",
        )
        .expect_err("stopped");
    assert_eq!(err.kind, ScriptErrorKind::Budget, "{}", err.message);
    assert!(began.elapsed().as_secs() < 2, "{:?}", began.elapsed());
    let mut vm = crate::LuauEngine
        .instantiate(Limits::default())
        .expect("vm");
    vm.load(
        &mut host,
        "same.lua",
        "local a = string.rep('x', 2000000)
         local t = { a .. 'c', a .. 'a', 'z', a .. 'b', a .. 'a' } table.sort(t)
         local ends = {} for i, v in t do ends[i] = string.sub(v, -1) end
         assert(table.concat(ends) == 'aabcz')",
    )
    .expect("sorted");
}
