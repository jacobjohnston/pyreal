//! Pyreal's Luau VM over a host of the harness's own: no game, no window, no file. The host answers
//! the calls the meta runner and the expression engine make with Pyreal's own code where the real
//! host would (`meta.parse`, `text.match`, `nav.parse`, the option names a meta may set), and with a
//! fixed made-up world ([`World`]) where the real host reads the game.

use std::collections::BTreeMap;

use pyreal_plugin_api::{CallError, Event, HostCalls, Limits, ScriptEngine, ScriptInstance, Value};
use pyreal_plugin_host::automation::hunt;
use pyreal_plugin_host::automation::metas;
use pyreal_plugin_host::automation::metawords;
use pyreal_plugin_host::calls::BOT_VERBS;
use pyreal_plugin_host::pattern::{first_match, Patterns};
use pyreal_plugin_lua::LuauEngine;

/// The harness's script (`harness.lua`).
const HARNESS: &str = include_str!("harness.lua");

/// The world the expression cases read: the same made-up character RynthAi's expression tests set
/// up (`ExpressionTests.cs`, `CharacterFunctions` and `Coordinates`), given as Pyreal's host gives
/// the game to the engine.
#[derive(Debug, Clone)]
pub struct World {
    pub player: Value,
    pub ints: BTreeMap<i64, i64>,
}

impl Default for World {
    fn default() -> Self {
        let vital = |current: i64, max: i64| Value::map().with("current", current).with("max", max);
        let base = |name: &str, base: i64| Value::map().with("name", name).with("base", base);
        let player = Value::map()
            .with("id", 0x5000_0A01_i64)
            .with("name", "Test Toon")
            .with("health", vital(150, 200))
            .with("stamina", vital(250, 300))
            .with("mana", vital(50, 400))
            .with(
                "vital_stats",
                Value::List(vec![
                    base("health", 180),
                    base("stamina", 280),
                    base("mana", 380),
                ]),
            )
            // 1500 burden units over a 100-strength character's 15000: a tenth.
            .with("burden", 0.1)
            // Landcell 0xA9B4001C at (96, 96, 48): 42.45N, 33.65E, 0.2Z.
            .with(
                "position",
                Value::map()
                    .with("cell", 0xA9B4_001C_i64)
                    .with("ns", 42.45)
                    .with("ew", 33.65)
                    .with("z", 48.0),
            );
        Self {
            player,
            ints: [(25, 275)].into(),
        }
    }
}

/// Whether Pyreal's host takes `name` as an option a meta sets: one of VTank's names it maps to a
/// feature or a setting, or one of the hunt's own (as `automation.set_option` in `calls.rs` reads
/// it).
#[must_use]
pub fn option_answered(name: &str) -> bool {
    metawords::reads_back(name) || hunt::is_option(name) || metawords::nothing_to_do(name)
}

/// What one chat line reached, by the calls the host saw while it was sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineTrace {
    /// The host calls, by name, other than the store's.
    pub ops: Vec<String>,
    /// `automation.set_option` answered it: the option and whether it was taken.
    pub option: Option<(String, bool)>,
    /// It was given to `chat.send` and refused there as a bot's command word.
    pub refused_bot_word: bool,
    /// It was given to `chat.send` and would go to the world.
    pub sent: bool,
    /// What the VM printed.
    pub console: Vec<String>,
}

/// The harness's host.
#[derive(Debug, Default)]
pub struct Host {
    store: BTreeMap<(String, String), Value>,
    patterns: Patterns,
    pub world: World,
    /// What the character carries, by its id: each item's fields.
    pub items: BTreeMap<i64, Value>,
    /// Seconds gone by on the plugin's clock.
    pub clock: f64,
    /// The next answer to the runner's `automation.metas_poll`.
    pub poll: Option<Value>,
    /// What the runner last published (`automation.metas_publish`).
    pub published: Option<Value>,
    timers: i64,
    requests: i64,
    /// Lines the VM printed.
    pub console: Vec<String>,
    /// Calls no answer here is written for, by name, with how often.
    pub unknown: BTreeMap<String, usize>,
    /// The chat line being sent (`store.world.harness_line`), from 1; 0 for none.
    line: usize,
    /// What each chat line reached, by its number.
    pub lines: BTreeMap<usize, LineTrace>,
}

fn arg_str(args: &[Value], i: usize) -> String {
    match args.get(i) {
        Some(Value::Str(s)) => s.clone(),
        Some(v) => v
            .as_f64()
            .map(|x| x.to_string())
            .or_else(|| v.as_bool().map(|b| b.to_string()))
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The verb of a typed line (`/vt opt set x` or `@vt ...`), lower case.
#[must_use]
pub fn verb_of(line: &str) -> Option<String> {
    let t = line.trim_start();
    let rest = t.strip_prefix('/').or_else(|| t.strip_prefix('@'))?;
    let verb: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    (!verb.is_empty()).then_some(verb)
}

impl Host {
    fn trace(&mut self) -> Option<&mut LineTrace> {
        if self.line == 0 {
            return None;
        }
        Some(self.lines.entry(self.line).or_default())
    }

    fn answer(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        let s = |i: usize| arg_str(args, i);
        Ok(match op {
            "meta.parse" => metas::parse(&s(0)).map_err(CallError::Failed)?,
            "nav.parse" => pyreal_plugin_host::navfile::parse(&s(0)).map_err(CallError::Failed)?,
            "text.match" => {
                let ignore_case = args.get(2).and_then(Value::as_bool).unwrap_or(false);
                let re = self
                    .patterns
                    .get(&s(0), ignore_case)
                    .map_err(CallError::Failed)?;
                first_match(re, &s(1))
            }
            "time.clock" => Value::Num(1000.0 + self.clock),
            // The fifth of April 2026, 18:09:01.
            "time.unix" => Value::Int(1_775_412_541),
            "task.timer" => {
                self.timers += 1;
                Value::Int(self.timers)
            }
            // Asked and never settled.
            "act.request" => {
                self.requests += 1;
                Value::Int(self.requests)
            }
            "automation.running" => Value::from("off"),
            "automation.metas_poll" => self.poll.take().unwrap_or(Value::Nil),
            "automation.metas_publish" => {
                self.published = args.first().cloned();
                Value::Nil
            }
            "automation.set_option" => {
                let name = s(0);
                let ok = option_answered(&name);
                if let Some(t) = self.trace() {
                    t.option = Some((name.clone(), ok));
                }
                if ok {
                    Value::map().with("ok", true)
                } else {
                    Value::map().with("ok", false).with(
                        "why",
                        format!("{name} is not an option this client's automation has."),
                    )
                }
            }
            "automation.option" => {
                if metawords::reads_back(&s(0)) {
                    Value::Bool(false)
                } else {
                    Value::Nil
                }
            }
            // A bot's command word the automation answers (`/vt opt set ...`): as the host reads it.
            // A word nothing answers, or an option it has no name for, is what the meta asked too much.
            "automation.command" => {
                let verb = s(0).to_ascii_lowercase();
                let words: Vec<String> = match args.get(1) {
                    Some(Value::List(l)) => l
                        .iter()
                        .map(|w| arg_str(std::slice::from_ref(w), 0))
                        .collect(),
                    _ => Vec::new(),
                };
                let word =
                    pyreal_plugin_host::botwords::read(&verb, &words).and_then(|w| match w {
                        pyreal_plugin_host::botwords::Word::MetaLine(line) => {
                            Err(metawords::sent_on_by_the_runner(&line))
                        }
                        w => Ok(w),
                    });
                match word {
                    Ok(_) => Value::map().with("ok", true),
                    Err(why) => {
                        if let Some(t) = self.trace() {
                            t.refused_bot_word = true;
                        }
                        Value::map().with("ok", false).with("why", why.as_str())
                    }
                }
            }
            "chat.send" => {
                let line = s(0);
                let bot = verb_of(&line).is_some_and(|v| BOT_VERBS.contains(&v.as_str()));
                if let Some(t) = self.trace() {
                    if bot {
                        t.refused_bot_word = true;
                    } else {
                        t.sent = true;
                    }
                }
                if bot {
                    let verb = verb_of(&line).unwrap_or_default();
                    return Err(CallError::BadArgs(format!(
                        "/{verb} is a bot's command word, never sent to the world"
                    )));
                }
                Value::Nil
            }
            "chat.print" => {
                let line = s(0);
                if let Some(t) = self.trace() {
                    t.console.push(line.clone());
                }
                self.console.push(line);
                Value::Nil
            }
            "player.get" => self.world.player.get(&s(0)).clone(),
            "player.int" => args
                .first()
                .and_then(Value::as_i64)
                .and_then(|k| self.world.ints.get(&k))
                .map_or(Value::Nil, |v| Value::Int(*v)),
            "object.exists" => Value::Bool(
                args.first().and_then(Value::as_i64) == self.world.player.get("id").as_i64()
                    || args
                        .first()
                        .and_then(Value::as_i64)
                        .is_some_and(|id| self.items.contains_key(&id)),
            ),
            "object.get" => {
                if let Some(item) = args
                    .first()
                    .and_then(Value::as_i64)
                    .and_then(|id| self.items.get(&id))
                {
                    item.get(&s(1)).clone()
                } else if args.first().and_then(Value::as_i64)
                    == self.world.player.get("id").as_i64()
                {
                    self.world.player.get(&s(1)).clone()
                } else {
                    Value::Nil
                }
            }
            "object.int" | "object.int64" | "object.float" | "object.string" | "object.bool"
            | "object.distance" | "object.health" => {
                let id = args.first().and_then(Value::as_i64).unwrap_or(0);
                let what = op.trim_start_matches("object.");
                let key = args
                    .get(1)
                    .map_or_else(|| what.to_owned(), |_| format!("{what}:{}", s(1)));
                let fields = self.items.get(&id).unwrap_or(&self.world.player);
                fields.get(&key).clone()
            }
            // An item with `on_ground` is in the world, any other the character's.
            "inventory.items" => Value::List(
                self.items
                    .iter()
                    .filter(|(_, item)| item.get("on_ground").is_nil())
                    .map(|(id, _)| Value::Int(*id))
                    .collect(),
            ),
            "world.find" => {
                let nil = Value::Nil;
                let filter = args.first().unwrap_or(&nil);
                let matches = |item: &Value| {
                    filter.as_map().into_iter().flatten().all(|(key, want)| {
                        if key == "within" {
                            return item.get("distance").as_f64() <= want.as_f64();
                        }
                        let field = if key == "class" && want.as_i64().is_some() {
                            "class_id"
                        } else {
                            key.as_str()
                        };
                        item.get(field) == want
                            || item
                                .get(field)
                                .as_f64()
                                .is_some_and(|v| want.as_f64() == Some(v))
                    })
                };
                Value::List(
                    self.items
                        .iter()
                        .filter(|(_, item)| matches(item))
                        .map(|(id, _)| Value::Int(*id))
                        .collect(),
                )
            }
            "magic.spell" => self.world.player.get(&format!("spell:{}", s(0))).clone(),
            "fellowship.members" | "magic.known" => Value::List(Vec::new()),
            "inventory.packs" => match self.world.player.get("packs") {
                Value::Nil => Value::List(Vec::new()),
                packs => packs.clone(),
            },
            "inventory.free_slots" => self.world.player.get("free_slots").clone(),
            "session.info" => self.world.player.get("session").clone(),
            "vendor.info" => self.world.player.get("vendor").clone(),
            "task.cancel"
            | "automation.metas_state"
            | "automation.metas_route"
            | "world.selection"
            | "inventory.open_container"
            | "ui.window"
            | "ui.close"
            | "task.error" => Value::Nil,
            other => {
                *self.unknown.entry(other.to_owned()).or_default() += 1;
                Value::Nil
            }
        })
    }
}

impl HostCalls for Host {
    fn call(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        match op {
            "store.get" => {
                let key = (arg_str(args, 0), arg_str(args, 1));
                return Ok(self.store.get(&key).cloned().unwrap_or(Value::Nil));
            }
            "store.set" => {
                let key = (arg_str(args, 0), arg_str(args, 1));
                let v = args.get(2).cloned().unwrap_or(Value::Nil);
                if key.0 == "world" && key.1 == "harness_line" {
                    self.line = v
                        .as_i64()
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(0);
                }
                if v.is_nil() {
                    self.store.remove(&key);
                } else {
                    self.store.insert(key, v);
                }
                return Ok(Value::Nil);
            }
            _ => {}
        }
        if let Some(t) = self.trace() {
            t.ops.push(op.to_owned());
        }
        self.answer(op, args)
    }

    fn console(&mut self, line: &str) {
        if let Some(t) = self.trace() {
            t.console.push(line.to_owned());
        }
        self.console.push(line.to_owned());
    }

    fn module_source(&mut self, _name: &str) -> Option<String> {
        None
    }
}

/// The limits the harness's VMs run under: far more time and memory than a plugin's, as the
/// harness loads whole metas in one entry.
fn limits() -> Limits {
    Limits {
        memory_bytes: 1 << 30,
        call_budget_ms: 600_000.0,
        stop_ms: 0.0,
        profile: false,
    }
}

/// A VM running the harness's script, one job at a time.
#[derive(Debug)]
pub struct Vm {
    instance: Box<dyn ScriptInstance>,
    pub host: Host,
}

impl Vm {
    /// A new VM with the bindings loaded.
    ///
    /// # Errors
    /// The VM could not be made.
    pub fn new() -> Result<Self, String> {
        let instance = LuauEngine
            .instantiate(limits())
            .map_err(|e| e.message.clone())?;
        Ok(Self {
            instance,
            host: Host::default(),
        })
    }

    /// Run one job (`{ kind = ..., ... }`, see `harness.lua`) and answer its result.
    ///
    /// # Errors
    /// The script failed.
    pub fn run(&mut self, job: Value) -> Result<Value, String> {
        let job_key = ("world".to_owned(), "harness_job".to_owned());
        let result_key = ("world".to_owned(), "harness_result".to_owned());
        self.host.store.insert(job_key.clone(), job);
        self.host.store.remove(&result_key);
        let r = self
            .instance
            .load(&mut self.host, "harness", HARNESS)
            .map_err(|e| e.message.clone());
        self.host.store.remove(&job_key);
        r?;
        Ok(self.host.store.remove(&result_key).unwrap_or(Value::Nil))
    }

    /// Run a script of its own in the VM (`dereth.meta` and `dereth.expr` at hand): the lines it
    /// printed.
    ///
    /// # Errors
    /// The script failed.
    pub fn script(&mut self, source: &str) -> Result<Vec<String>, String> {
        self.host.console.clear();
        self.instance
            .load(&mut self.host, "script", source)
            .map_err(|e| e.message.clone())?;
        Ok(std::mem::take(&mut self.host.console))
    }

    /// `secs` go by and the timer set last is due: the lines it printed.
    ///
    /// # Errors
    /// What it runs failed.
    pub fn last_timer_after(&mut self, secs: f64) -> Result<Vec<String>, String> {
        self.host.clock += secs;
        self.host.console.clear();
        let due = Event::new("task.timer", Value::map().with("id", self.host.timers));
        self.instance
            .deliver(&mut self.host, &due)
            .map_err(|e| e.message.clone())?;
        Ok(std::mem::take(&mut self.host.console))
    }
}

/// Pyreal's own meta runner (`pyreal.metas_runner`, the package the client loads to play the
/// chosen meta), loaded in a VM of its own over the harness's host.
#[derive(Debug)]
pub struct Runner {
    instance: Box<dyn ScriptInstance>,
    pub host: Host,
    timer: i64,
}

impl Runner {
    /// The runner, loaded.
    ///
    /// # Errors
    /// The VM could not be made or the runner did not load.
    pub fn new() -> Result<Self, String> {
        let mut instance = LuauEngine
            .instantiate(limits())
            .map_err(|e| e.message.clone())?;
        let mut host = Host::default();
        instance
            .load(&mut host, "main", "require(\"pyreal.metas_runner\")\n")
            .map_err(|e| e.message.clone())?;
        let timer = host.timers;
        if timer == 0 {
            return Err("the meta runner set no timer".into());
        }
        Ok(Self {
            instance,
            host,
            timer,
        })
    }

    /// Choose the meta `name` with `text`, as the Metas tab does, with its switch off: what the
    /// runner published of it (`loaded`, `error`, `unsupported`, `state`, ...).
    ///
    /// # Errors
    /// The runner's timer failed, or it published nothing.
    pub fn choose(&mut self, name: &str, text: &str) -> Result<Value, String> {
        let ask = Value::map()
            .with("kind", "choose")
            .with("name", name)
            .with("text", text);
        self.poll(vec![ask], false)?;
        self.host
            .published
            .take()
            .ok_or_else(|| "the runner published nothing".to_owned())
    }
    /// One poll of the runner's, as the host answers it: these asks, and whether the meta's switch
    /// is on.
    ///
    /// # Errors
    /// The runner's timer failed.
    pub fn poll(&mut self, asks: Vec<Value>, on: bool) -> Result<(), String> {
        let mut due = self.timers();
        let asked = !asks.is_empty();
        self.host.poll = Some(Value::map().with("asks", Value::List(asks)).with("on", on));
        self.host.published = None;
        self.timer(self.timer)?;
        // A slow load sleeps between its slices, each a timer of its own.
        while asked && due < self.timers() {
            due += 1;
            self.timer(due)?;
        }
        Ok(())
    }

    /// The timer `id` (from 1, in the order they were set) is due.
    ///
    /// # Errors
    /// What it runs failed.
    pub fn timer(&mut self, id: i64) -> Result<(), String> {
        self.instance
            .deliver(
                &mut self.host,
                &Event::new("task.timer", Value::map().with("id", id)),
            )
            .map(|_| ())
            .map_err(|e| e.message.clone())
    }

    /// How many timers were set: the last one's `id`.
    #[must_use]
    pub fn timers(&self) -> i64 {
        self.host.timers
    }
}
