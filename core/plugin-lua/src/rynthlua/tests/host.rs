//! A host for the tests: a small world of plain values, and what a script did to it.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

use pyreal_plugin_api::{CallError, Event, HostCalls, Value};

use crate::rynthlua::{
    instance, instance_with_clock, Duration, Limits, Rc, ScriptInstance, VmClock, START, TICK,
};

/// A clock that moves on a little each time it is read, and as far as it is told.
#[derive(Debug, Default)]
pub struct Ticking(Cell<u64>);

impl Ticking {
    pub fn pass(&self, ms: u64) {
        self.0.set(self.0.get() + ms * 1000);
    }
}

impl VmClock for Ticking {
    fn now(&self) -> Duration {
        self.0.set(self.0.get() + 2);
        Duration::from_micros(self.0.get())
    }
}

/// How the host answers the next action of a name.
#[derive(Debug, Clone)]
pub enum Answer {
    Done(Value),
    Fail(&'static str),
    Refuse(&'static str),
}

pub const ME: u32 = 0x5000_0001;
pub const SWORD: u32 = 0x8000_0001;
pub const COINS: u32 = 0x8000_0002;
pub const HELM: u32 = 0x8000_0003;
pub const DRUDGE: u32 = 0x8000_0010;

/// What the script printed and asked, and the world it asks of.
#[derive(Debug, Default)]
pub struct Host {
    pub console: Vec<String>,
    pub ended: Option<String>,
    timers: i64,
    pub chat: Vec<String>,
    pub sent: Vec<String>,
    /// Chat lines the host still takes this turn; none is no limit.
    pub room: Option<usize>,
    pub words: Vec<String>,
    pub files: BTreeMap<String, String>,
    pub options: BTreeMap<String, Value>,
    pub store: BTreeMap<String, Value>,
    pub objects: BTreeMap<u32, Value>,
    pub player: Value,
    pub session: Value,
    pub trade: Value,
    pub vendor: Value,
    pub acts: Vec<(String, Value)>,
    pub answers: BTreeMap<String, VecDeque<Answer>>,
    pub events: Vec<Event>,
    pub commands: Vec<String>,
    pub frame: Option<(Value, Vec<u8>)>,
    pub textures: BTreeMap<i64, (i64, i64, usize)>,
    pub huds: Vec<Value>,
    pub copied: Vec<String>,
    /// Who holds each kind of combat handler, and why a script may hold none.
    pub holds: BTreeMap<String, String>,
    pub refuses: Option<&'static str>,
    pub takes: Vec<Value>,
    pub replies: Vec<Value>,
    pub eaten: usize,
    pub selected: Value,
    pub open: Value,
    next: i64,
}

fn json(text: &str) -> Value {
    Value::from_json(text).expect("the fixture reads")
}

impl Host {
    /// A character in the world with a sword and some coins, and a drudge near by.
    pub fn in_world() -> Self {
        let place = |x: f64| {
            Value::map()
                .with("cell", 0xA9B4_0001_u32)
                .with("x", x)
                .with("y", 10.0)
                .with("z", 0.0)
                .with("ns", 42.5)
                .with("ew", 33.6)
                .with("heading", 90.0)
        };
        let object = |id: u32, name: &str, class: i64, ty: i64| {
            Value::map()
                .with("id", id)
                .with("name", name)
                .with("class_id", class)
                .with("type", ty)
                .with("wcid", 1_i64)
        };
        let mut objects = BTreeMap::new();
        objects.insert(
            ME,
            object(ME, "Tester", 24, 0x10).with("position", place(10.0)),
        );
        objects.insert(
            SWORD,
            object(SWORD, "Sword", 1, 1)
                .with("container", ME)
                .with("wcid", 7_i64),
        );
        objects.insert(
            HELM,
            object(HELM, "Leather Cap", 2, 2)
                .with("wielder", ME)
                .with("slot", 1_i64)
                .with("wcid", 8_i64),
        );
        objects.insert(
            COINS,
            object(COINS, "Pyreal", 7, 0x40)
                .with("container", ME)
                .with("stack", 100_i64)
                .with("max_stack", 25000_i64)
                .with("wcid", 273_i64),
        );
        objects.insert(
            DRUDGE,
            object(DRUDGE, "Drudge Skulker", 5, 0x10).with("position", place(13.0)),
        );
        let player = json(
            r#"{"name":"Tester","level":20,"health":{"current":80,"max":100},
            "stamina":{"current":90,"max":110},"mana":{"current":70,"max":120},
            "xp":{"total":1000,"unassigned":50},"luminance":{"earned":0,"max":0},
            "combat_mode":1,"vitae":1.0,"busy":false,
            "attributes":[{"id":1,"name":"Strength","current":100,"base":90},
                {"id":2,"name":"Endurance","current":80,"base":70},
                {"id":3,"name":"Quickness","current":60,"base":60},
                {"id":4,"name":"Coordination","current":50,"base":50},
                {"id":5,"name":"Focus","current":40,"base":40},
                {"id":6,"name":"Self","current":30,"base":30}],
            "skills":[{"id":34,"name":"War Magic","current":150,"base":140,"training":"trained"}],
            "vital_stats":[{"id":1,"base":95}],
            "enchantments":[{"spell":2,"name":"Strength Self I","remaining":600.0}],
            "info":{"encumbrance":500,"capacity":15000}}"#,
        )
        .with("id", ME)
        .with("position", place(10.0));
        Self {
            objects,
            player,
            session: Value::map()
                .with("context", "world")
                .with("world", "Test")
                .with("portal_space", false),
            ..Self::default()
        }
    }

    /// The next action named `op` goes so; without one it succeeds.
    pub fn answer(&mut self, op: &str, answer: Answer) {
        self.answers
            .entry(op.to_owned())
            .or_default()
            .push_back(answer);
    }

    fn find(&self, filter: &Value) -> Value {
        let id = |key: &str| filter.get(key).as_i64();
        let list = self.objects.iter().filter(|(_, o)| {
            ["container", "wielder", "wcid"]
                .iter()
                .all(|k| id(k).is_none() || o.get(k).as_i64() == id(k))
                && filter.get("name_contains").as_str().is_none_or(|n| {
                    let name = o.get("name").as_str().unwrap_or_default().to_lowercase();
                    name.contains(&n.to_lowercase())
                })
                && (id("class").is_none() || o.get("class_id").as_i64() == id("class"))
        });
        Value::List(list.map(|(id, _)| Value::from(*id)).collect())
    }

    fn act(&mut self, args: &[Value]) -> Result<Value, CallError> {
        let name = args[0].as_str().unwrap_or_default().to_owned();
        self.acts.push((name.clone(), args[1].clone()));
        let answer = self
            .answers
            .get_mut(&name)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Answer::Done(Value::Nil));
        if name == "combat.set_mode" {
            let mode = if args[1].get("mode").as_str() == Some("peace") {
                1
            } else {
                8_i64
            };
            self.player = std::mem::take(&mut self.player).with("combat_mode", mode);
        }
        if let ("act.select", id) = (name.as_str(), args[1].get("id")) {
            self.selected = id.clone();
        }
        self.next += 1;
        let data = Value::map().with("id", self.next);
        match answer {
            Answer::Refuse(why) => return Err(CallError::Failed(why.to_owned())),
            Answer::Done(v) => self
                .events
                .push(Event::new("action.completed", data.with("value", v))),
            Answer::Fail(why) => self
                .events
                .push(Event::new("action.failed", data.with("reason", why))),
        }
        Ok(Value::Int(self.next))
    }
}

impl Host {
    /// Each kind the script asks for, unless another holds it.
    fn take(&mut self, wants: &Value) -> Result<Value, CallError> {
        self.takes.push(wants.clone());
        if let Some(why) = self.refuses {
            return Err(CallError::Failed(why.to_owned()));
        }
        let mut out = self.holders();
        for kind in ["attack", "heal"] {
            let want = wants.get(kind).as_bool() == Some(true);
            let other = self.holds.get(kind).is_some_and(|who| who != "test");
            if want && !other {
                self.holds.insert(kind.to_owned(), "test".to_owned());
                out = out.with(&format!("{kind}_owner"), "test");
            } else if !other && self.holds.remove(kind).is_some() {
                out = out.with(&format!("{kind}_owner"), Value::Nil);
            }
            out = out.with(kind, want && !other);
        }
        Ok(out)
    }

    fn holders(&self) -> Value {
        ["attack", "heal"].iter().fold(Value::map(), |v, kind| {
            v.with(&format!("{kind}_owner"), self.holds.get(*kind).cloned())
        })
    }
}

impl HostCalls for Host {
    #[allow(clippy::too_many_lines)]
    fn call(&mut self, op: &str, args: &[Value]) -> Result<Value, CallError> {
        let text = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or_default();
        let object = |i: usize| {
            args.get(i)
                .and_then(Value::as_i64)
                .and_then(|i| self.objects.get(&u32::try_from(i).ok()?))
        };
        Ok(match op {
            "rynth.ended" => {
                self.ended = Some(text(0).to_owned());
                Value::Nil
            }
            "rynth.huds" => {
                self.huds = args[0].as_list().unwrap_or_default().to_vec();
                Value::Nil
            }
            "rynth.combat_take" => return self.take(&args[0]),
            "rynth.combat_info" => self.holders(),
            "rynth.combat_answer" => {
                self.replies.push(args[0].clone());
                true.into()
            }
            "rynth.eat" => {
                self.eaten += 1;
                Value::Nil
            }
            "task.timer" => {
                self.timers += 1;
                Value::Int(self.timers)
            }
            "files.package" if text(0) == "lib/util.lua" => {
                Value::Str("return { twice = function(n) return n * 2 end }".to_owned())
            }
            "files.data" => self.files.get(text(0)).cloned().into(),
            "files.data_list" => {
                Value::List(self.files.keys().map(|k| k.as_str().into()).collect())
            }
            "files.save_data" => {
                self.files.insert(text(0).to_owned(), text(1).to_owned());
                true.into()
            }
            "files.delete_data" => self.files.remove(text(0)).is_some().into(),
            "store.get" => self
                .store
                .get(&format!("{}/{}", text(0), text(1)))
                .cloned()
                .unwrap_or_default(),
            "store.set" => {
                self.store.insert(
                    format!("{}/{}", text(0), text(1)),
                    args.get(2).cloned().unwrap_or_default(),
                );
                Value::Nil
            }
            "chat.print" => {
                self.chat.push(text(0).to_owned());
                Value::Nil
            }
            "chat.send" => {
                if self.room == Some(0) {
                    return Err(CallError::Failed(
                        "a plugin may send one chat line a second (three at once)".to_owned(),
                    ));
                }
                self.room = self.room.map(|n| n - 1);
                self.sent.push(text(0).to_owned());
                Value::Nil
            }
            "commands.add" => {
                self.commands.push(text(0).to_owned());
                Value::Nil
            }
            "automation.command" => {
                let words = args[1].as_list().unwrap_or_default();
                let words: Vec<_> = words.iter().filter_map(Value::as_str).collect();
                self.words.push(format!("{} {}", text(0), words.join(" ")));
                Value::map().with("ok", true)
            }
            "automation.option" => self.options.get(text(0)).cloned().unwrap_or_default(),
            "automation.set_option" => {
                let known = self.options.contains_key(text(0));
                if known {
                    self.options.insert(text(0).to_owned(), args[1].clone());
                }
                Value::map().with("ok", known)
            }
            "automation.running" => "stopped".into(),
            "act.request" => return self.act(args),
            "object.exists" => object(0).is_some().into(),
            "object.get" => object(0).map_or(Value::Nil, |o| o.get(text(1)).clone()),
            "world.find" => self.find(&args[0]),
            "inventory.items" => {
                let me = Some(i64::from(ME));
                Value::List(
                    self.objects
                        .iter()
                        .filter(|(_, o)| {
                            o.get("container").as_i64() == me || o.get("wielder").as_i64() == me
                        })
                        .map(|(id, _)| Value::from(*id))
                        .collect(),
                )
            }
            "player.get" => self.player.get(text(0)).clone(),
            "session.info" => self.session.clone(),
            "inventory.open_container" => self.open.clone(),
            "world.selection" => self.selected.clone(),
            "trade.info" => self.trade.clone(),
            "vendor.info" => self.vendor.clone(),
            "magic.known" => Value::List(vec![
                Value::map()
                    .with("id", 1_i64)
                    .with("name", "Strength Other I"),
                Value::map()
                    .with("id", 2_i64)
                    .with("name", "Strength Self I"),
            ]),
            "magic.spell" => Value::map().with("name", "Strength Self I"),
            "nav.sight" => true.into(),
            "time.unix" => Value::Num(1_700_000_000.0),
            "time.clock" => Value::Num(100.0),
            "ui.immediate.frame" => {
                let bytes = args.get(1).and_then(Value::as_bytes).unwrap_or_default();
                self.frame = Some((args[0].clone(), bytes.to_vec()));
                Value::Nil
            }
            "ui.immediate.texture" => {
                let n = |i: usize| args[i].as_i64().unwrap_or_default();
                let size = args[4].as_bytes().unwrap_or_default().len();
                self.textures.insert(n(0), (n(1), n(2), size));
                Value::Nil
            }
            "ui.immediate.icon" => Value::Bool(true),
            "ui.immediate.copy" => {
                self.copied.push(text(0).to_owned());
                Value::Nil
            }
            _ => Value::Nil,
        })
    }
    fn console(&mut self, text: &str) {
        self.console.push(text.to_owned());
    }
    fn note(&mut self, _text: &str) {}
    fn module_source(&mut self, _name: &str) -> Option<String> {
        None
    }
}

pub struct Script {
    pub vm: Box<dyn ScriptInstance>,
    pub host: Host,
    clock: Option<Rc<Ticking>>,
}

impl Script {
    pub fn start(source: &str) -> Self {
        Self::on(Host::default(), source)
    }

    /// With a character in the world.
    pub fn in_world(source: &str) -> Self {
        Self::on(Host::in_world(), source)
    }

    pub fn on(host: Host, source: &str) -> Self {
        Self::with_clock(host, "test", source, Some(Rc::default()))
    }

    /// In the world, under a name of its own.
    pub fn named(name: &str, source: &str) -> Self {
        Self::with_clock(Host::in_world(), name, source, Some(Rc::default()))
    }

    /// One timed by the machine's clock.
    pub fn start_timed(source: &str) -> Self {
        Self::with_clock(Host::default(), "test", source, None)
    }

    fn with_clock(host: Host, name: &str, source: &str, clock: Option<Rc<Ticking>>) -> Self {
        let limits = Limits {
            call_budget_ms: 50.0,
            stop_ms: 100.0,
            ..Limits::default()
        };
        let vm = match clock.clone() {
            Some(c) => instance_with_clock(limits, c),
            None => instance(limits),
        }
        .expect("a VM");
        let mut s = Self { vm, host, clock };
        s.send(
            START,
            Value::map()
                .with("name", name)
                .with("file", "test.lua")
                .with("source", source)
                .with("folder", true),
        );
        s
    }

    pub fn send(&mut self, name: &str, data: Value) {
        self.vm
            .deliver(&mut self.host, &Event::new(name, data))
            .expect("the scheduler does not fail");
    }

    pub fn tick(&mut self, times: usize) {
        for _ in 0..times {
            for e in std::mem::take(&mut self.host.events) {
                self.vm.deliver(&mut self.host, &e).expect("an answer");
            }
            self.send(TICK, Value::map().with("ms", 4.0).with("macro", true));
        }
    }

    /// Turns with `ms` between them.
    pub fn run(&mut self, times: usize, ms: u64) {
        for _ in 0..times {
            self.clock.as_ref().expect("a clock of the test's").pass(ms);
            self.tick(1);
        }
    }

    pub fn said(&self) -> Vec<&str> {
        self.host.console.iter().map(String::as_str).collect()
    }
}
