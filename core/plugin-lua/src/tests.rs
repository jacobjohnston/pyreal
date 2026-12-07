//! The engine against a recording host: the bindings reach the host with the right operations, and
//! the sandbox, the budget and the memory cap hold. Every VM here reads a test clock, never the
//! machine's: an outcome does not depend on how fast or loaded the machine is.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use pyreal_plugin_api::{
    CallError, Event, HostCalls, Limits, ScriptErrorKind, ScriptInstance, Value, VmClock,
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
}

impl HostCalls for Recorder {
    fn call(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        self.calls.push((op.to_owned(), args.to_vec()));
        match op {
            "task.timer" => {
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
            "time.clock" => Ok(Value::Num(12.5)),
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
