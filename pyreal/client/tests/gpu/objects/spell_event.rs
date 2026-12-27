//! A live event as the client works through one: monsters and players fighting in a crowd with a
//! hundred spells in the air, sent as the server sends them, timed step by step. Every message
//! goes in as an encrypted datagram and through the client's own frame: the network, the object
//! tables, physics and collision, motions, scripts, particles, sound, chat and the interface, then
//! the drawing. Fixture: the retail dats, a graphics device and the recorded sessions' players.

use pyreal_client::app::App;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::perf_capture::STEP_COLUMNS;
use pyreal_client_runtime::platform::clock::HEADLESS_STEP;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_primitives::num::math::{cosf, sinf};
use pyreal_primitives::{CellId, LandblockId, ObjectId, Vec3};
use pyreal_protocol::movement as m;
use pyreal_protocol::objects::{
    EffectsPlayScriptType, ItemCreateObject, ItemDeleteObject, ItemSetState, LoginCreatePlayer,
    ObjectCreatePayload,
};
use pyreal_protocol::types::physicsdesc::{flags, PhysicsEventStamp};
use pyreal_protocol::types::{Frame, Origin, PositionWire, Quat};
use pyreal_protocol::{Message, Opcode};

use crate::common::gpu_lock;
use crate::net::late_receivers::{recorded, Peer};

/// The land of 26 December 2026's event at Qalaba'r, and the middle of its crowd.
const BLOCK: u32 = 0x8F0C;
const MIDDLE: (f32, f32) = (36.0, 84.0);

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const PLAYERS: u32 = 0x5000_0100;
const MONSTERS: u32 = 0x8000_1000;
const BOLTS: u32 = 0x8100_0000;

/// A war spell's setup, script table and scale, one of each element.
const SPELLS: [(u32, u32, f32); 7] = [
    (0x0200_040D, 0x3400_0005, 1.0),
    (0x0200_03F4, 0x3400_0006, 0.4),
    (0x0200_03F6, 0x3400_000B, 0.5),
    (0x0200_03FA, 0x3400_0009, 1.0),
    (0x0200_03F0, 0x3400_0007, 1.0),
    (0x0200_03FC, 0x3400_0008, 0.5),
    (0x0200_03F3, 0x3400_0009, 0.4),
];
/// A spell's state in flight, and once it has hit: ethereal, unseen, its light out.
const FLYING: u32 = 0x0002_0B48;
const SPENT: u32 = 0x40 | 0x4 | 0x10 | 0x20 | 0x100;
/// The play scripts of a spell's start and its hit.
const LAUNCH: i32 = 4;
const EXPLODE: i32 = 5;
/// How long the server keeps a spell that has hit, seconds.
const KEPT: f64 = 5.0;

/// Motion commands, as the wire's 16-bit indices.
const READY: u16 = 0x0003;
const RUN: u16 = 0x0007;
const CASTS: [u16; 4] = [0x002B, 0x0032, 0x0034, 0x0030];
const ATTACKS: [u16; 3] = [0x0062, 0x0063, 0x0064];
const HAND_COMBAT: u16 = 0x003C;
const MAGIC: u16 = 0x0049;

/// Repeatable numbers.
struct Rolls(u64);

impl Rolls {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        #[allow(clippy::cast_precision_loss)]
        let v = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
        v
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        let _ = self.unit();
        usize::try_from(self.0 >> 33).expect("a word") % n
    }
}

struct Body {
    id: ObjectId,
    monster: bool,
    home: (f32, f32),
    turn: f32,
    stamp: u16,
    next_place: f64,
    next_motion: f64,
    running: bool,
}

struct Bolt {
    id: ObjectId,
    hits: f64,
}

struct Event {
    app: App,
    peer: Peer,
    rolls: Rolls,
    now: f64,
    bodies: Vec<Body>,
    flying: Vec<Bolt>,
    spent: Vec<Bolt>,
    in_flight: usize,
    made: u32,
    next_chat: f64,
}

fn facing(heading: f32) -> Quat {
    let half = (heading - std::f32::consts::FRAC_PI_2) / 2.0;
    Quat {
        w: cosf(half),
        x: 0.0,
        y: 0.0,
        z: sinf(half),
    }
}

/// The outdoor cell of the event's block that holds (`x`, `y`).
fn cell(x: f32, y: f32) -> u32 {
    let at = |v: f32| u32::try_from(pyreal_primitives::num::floor_to_i32(v / 24.0)).unwrap_or(0);
    (BLOCK << 16) | (at(x).min(7) * 8 + at(y).min(7) + 1)
}

fn ground(app: &App, x: f32, y: f32) -> f32 {
    let character = app.world_state().and_then(|w| w.character.as_ref());
    let world = &character.expect("a body").world;
    let id = CellId(cell(x, y));
    let land = world
        .land()
        .landblock(LandblockId(u16::try_from(BLOCK).expect("a block")))
        .expect("the event's land");
    let poly = land
        .find_terrain_poly(
            u16::try_from(id.0 & 0xFFFF).expect("a cell"),
            Vec3::new(x, y, 0.0),
        )
        .expect("land under the event");
    let n = poly.plane.normal;
    -(poly.plane.d + n.x * x + n.y * y) / n.z
}

fn place(app: &App, x: f32, y: f32, up: f32, heading: f32) -> PositionWire {
    PositionWire {
        objcell_id: cell(x, y),
        frame: Frame {
            origin: Vec3::new(x, y, ground(app, x, y) + up).into(),
            orientation: facing(heading),
        },
    }
}

impl Event {
    fn new() -> Self {
        let mut args: Vec<String> = ["--headless", "--dat-dir"].map(str::to_owned).to_vec();
        args.push(pyreal_dat::testing::dat_dir().display().to_string());
        if let Some(p) = std::env::var_os("PYREAL_EVENT_PREFS") {
            args.push("--prefs".into());
            args.push(p.to_string_lossy().into_owned());
        }
        let mut cfg = Config::from_args_and_prefs_at(&args, std::path::Path::new(""))
            .expect("the run's settings");
        let size = std::env::var("PYREAL_EVENT_SIZE").unwrap_or_else(|_| "1280x720".into());
        let (w, h) = size.split_once('x').expect("a size");
        cfg.width = w.parse().expect("a width");
        cfg.height = h.parse().expect("a height");
        cfg.ui = true;
        // Named and never reached, so the interface shows this player and not its sample one.
        cfg.host = "127.0.0.1".into();
        cfg.connect = false;
        cfg.landblock = u16::try_from(BLOCK).expect("a block");
        cfg.base_pack = std::env::var_os("PYREAL_BASE_PACK").map(std::path::PathBuf::from);
        let scene = SceneConfig {
            landblock: cfg.landblock,
            land_radius: cfg.land_radius,
            scenery_radius: cfg.scenery_radius,
            render: cfg.render,
            character: true,
            time_of_day: Some(0.5),
            ..SceneConfig::default()
        };
        let mut app = App::new(cfg).expect("a headless App over the retail dats");
        app.start_shell().expect("the interface");
        // The built-in plugins and automation look at every frame, switched off as at the event.
        pyreal_client::plugins::DesktopPlugins::default().install(&mut app);
        app.load_static_scene(scene).expect("the event's land");
        let ui = &mut app.shell_mut().horizon_mut().expect("the interface").ui;
        ui.screen = pyreal_horizon::ui::Screen::Game;
        ui.options.screen = pyreal_horizon::options::StartScreen::Game;
        ui.options.key_layout = Some(pyreal_horizon::options::KeyLayout::Modern);
        // Played as the windowed client plays, not as a capture that waits for everything.
        app.renderer_mut().bridge.as_mut().expect("a bridge").settle = false;
        assert!(app.frame());
        let (peer, net) = Peer::new();
        app.attach_replay_network(net).expect("a server's end");
        let mut event = Self {
            app,
            peer,
            rolls: Rolls(0x9E37_79B9_7F4A_7C15),
            now: 0.0,
            bodies: Vec::new(),
            flying: Vec::new(),
            spent: Vec::new(),
            in_flight: 0,
            made: 0,
            next_chat: 0.0,
        };
        event.player();
        event
    }

    fn send<M: Message>(&mut self, queue: u16, m: &M) {
        let blob = pyreal_protocol::write_blob(m).expect("a message");
        self.peer.send(&mut self.app, queue, blob);
    }

    /// The player, a recorded one's looks, at the crowd's edge looking in.
    fn player(&mut self) {
        let (x, y) = (MIDDLE.0, MIDDLE.1 - 22.0);
        let at = place(&self.app, x, y, 0.0, std::f32::consts::FRAC_PI_2);
        let world = self.app.probe_mut().world_state_mut().expect("a world");
        let body = world.character.as_mut().expect("a body");
        let to = pyreal_primitives::Position {
            cell: CellId(at.objcell_id),
            frame: pyreal_primitives::Frame {
                origin: at.frame.origin.into(),
                ..Default::default()
            },
        };
        assert!(
            body.world.enter_world(body.handle, &to),
            "the player stands there"
        );
        let mut p = super::burst::dressed_bodies().swap_remove(0);
        p.physicsdesc.position = Some(at);
        self.send(10, &LoginCreatePlayer { player_id: PLAYER });
        self.create(PLAYER, p);
        // What puts the client in the world and lets the interface's messages through.
        let described = recorded("fellowship-one-vassal", Opcode::LOGIN_PLAYER_DESCRIPTION)
            .pop()
            .expect("a recorded player description");
        self.peer.replay(&mut self.app, described);
        for _ in 0..30 {
            assert!(self.app.frame());
        }
    }

    fn create(&mut self, id: ObjectId, mut p: ObjectCreatePayload) {
        p.id = id;
        p.physicsdesc.bitfield |= flags::POSITION | flags::TIMESTAMPS;
        p.physicsdesc.bitfield &= !(flags::PARENT | flags::CHILDREN | flags::MOVEMENT);
        p.physicsdesc.state &= !pyreal_physics::PhysicsState::HIDDEN_PS;
        p.physicsdesc.parent = None;
        p.physicsdesc.children = None;
        p.physicsdesc.movement = None;
        p.physicsdesc.timestamps = pyreal_protocol::types::PhysicsTimestamps {
            instance: 1,
            ..Default::default()
        };
        self.send(10, &ItemCreateObject(p));
    }

    /// `monsters` of the event's two kinds in the middle and `players` round them.
    fn crowd(&mut self, monsters: u32, players: u32) {
        let looks = super::burst::dressed_bodies();
        for k in 0..monsters + players {
            let monster = k < monsters;
            let a = self.rolls.between(0.0, std::f32::consts::TAU);
            let d = if monster {
                9.0 * self.rolls.unit().sqrt()
            } else {
                self.rolls.between(15.0, 21.0)
            };
            let home = (MIDDLE.0 + d * cosf(a), MIDDLE.1 + d * sinf(a));
            let id = ObjectId(if monster {
                MONSTERS + k
            } else {
                PLAYERS + k - monsters
            });
            let mut p = if monster {
                let mut p = ObjectCreatePayload::default();
                let (setup, motions, sounds, scripts, scale, name) = if k % 2 == 0 {
                    (
                        0x0200_06A3,
                        0x0900_008F,
                        0x2000_0056,
                        0x3400_0075,
                        1.7,
                        "Fire Elemental",
                    )
                } else {
                    (
                        0x0200_1410,
                        0x0900_000A,
                        0x2000_0013,
                        0x3400_0026,
                        1.0,
                        "Tumerok Warrior",
                    )
                };
                let d = &mut p.physicsdesc;
                d.bitfield =
                    flags::SETUP | flags::MTABLE | flags::STABLE | flags::PETABLE | flags::OBJSCALE;
                d.state = 0x408;
                d.setup_id = Some(setup);
                d.mtable_id = Some(motions);
                d.stable_id = Some(sounds);
                d.phstable_id = Some(scripts);
                d.object_scale = Some(scale);
                p.wdesc.name = name.into();
                p.wdesc.obj_type = 0x10;
                p.wdesc.bitfield = 0x14;
                p
            } else {
                looks[usize::try_from(k).expect("a few") % looks.len()].clone()
            };
            p.physicsdesc.position = Some(place(&self.app, home.0, home.1, 0.0, a));
            self.create(id, p);
            let (next_place, next_motion) = (
                self.now + f64::from(self.rolls.unit()),
                self.now + f64::from(self.rolls.unit()) * 2.0,
            );
            self.bodies.push(Body {
                id,
                monster,
                home,
                turn: a,
                stamp: 1,
                next_place,
                next_motion,
                running: false,
            });
        }
    }

    /// One spell thrown from the players' ring across the crowd.
    fn throw(&mut self, already: f32) {
        let kind = usize::try_from(self.made).expect("a count") % SPELLS.len();
        let (setup, scripts, scale) = SPELLS[kind];
        self.made += 1;
        let id = ObjectId(BOLTS + self.made);
        let a = self.rolls.between(0.0, std::f32::consts::TAU);
        let side = self.rolls.between(-6.0, 6.0);
        let speed = self.rolls.between(14.0, 18.0);
        let life = self.rolls.between(0.8, 1.6);
        let from = 19.0 - speed * life * already;
        let (x, y) = (
            MIDDLE.0 + from * cosf(a) - side * sinf(a),
            MIDDLE.1 + from * sinf(a) + side * cosf(a),
        );
        let up = self.rolls.between(1.0, 2.2);
        let mut p = ObjectCreatePayload::default();
        let d = &mut p.physicsdesc;
        d.bitfield = flags::SETUP | flags::PETABLE | flags::OBJSCALE | flags::VELOCITY;
        d.state = FLYING;
        d.setup_id = Some(setup);
        d.phstable_id = Some(scripts);
        d.object_scale = Some(scale);
        d.velocity = Some(Vec3::new(-speed * cosf(a), -speed * sinf(a), 0.0).into());
        d.position = Some(place(&self.app, x, y, up, a + std::f32::consts::PI));
        p.wdesc.name = "Bolt".into();
        self.create(id, p);
        let intensity = [0.6, 0.8, 1.0][self.rolls.below(3)];
        self.send(
            10,
            &EffectsPlayScriptType {
                id,
                script_type: LAUNCH,
                intensity,
            },
        );
        self.flying.push(Bolt {
            id,
            hits: self.now + f64::from(life * (1.0 - already)),
        });
    }

    /// Spells that reach their targets, as the server ends them, and new ones in their places.
    fn spells(&mut self) {
        let now = self.now;
        let (hit, on): (Vec<_>, Vec<_>) = std::mem::take(&mut self.flying)
            .into_iter()
            .partition(|b| b.hits <= now);
        self.flying = on;
        for b in hit {
            self.send(
                10,
                &ItemSetState {
                    id: b.id,
                    state: SPENT,
                    timestamps: PhysicsEventStamp {
                        instance: 1,
                        event: 1,
                    },
                },
            );
            self.send(
                10,
                &EffectsPlayScriptType {
                    id: b.id,
                    script_type: EXPLODE,
                    intensity: 0.8,
                },
            );
            self.send(
                10,
                &pyreal_protocol::movement::MovementVectorUpdate {
                    id: b.id,
                    timestamps: PhysicsEventStamp {
                        instance: 1,
                        event: 1,
                    },
                    ..Default::default()
                },
            );
            // Blood from whoever it hit.
            if !self.bodies.is_empty() {
                let k = self.rolls.below(self.bodies.len());
                let id = self.bodies[k].id;
                self.send(
                    10,
                    &EffectsPlayScriptType {
                        id,
                        script_type: 0x1C,
                        intensity: 0.5,
                    },
                );
            }
            self.spent.push(Bolt {
                id: b.id,
                hits: now + KEPT,
            });
        }
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.spent)
            .into_iter()
            .partition(|b| b.hits <= now);
        self.spent = kept;
        for b in gone {
            self.send(
                10,
                &ItemDeleteObject {
                    id: b.id,
                    instance_sequence: 1,
                },
            );
        }
        while self.flying.len() < self.in_flight {
            self.throw(0.0);
        }
    }

    /// The crowd's moves: places twice a second, a new motion every second or two.
    #[allow(clippy::cast_possible_truncation)]
    fn moves(&mut self) {
        for k in 0..self.bodies.len() {
            let speed = if self.bodies[k].monster { 0.5 } else { 0.15 };
            let angle = self.bodies[k].turn + (self.now * speed) as f32;
            let (x, y) = (
                self.bodies[k].home.0 + 2.0 * cosf(angle),
                self.bodies[k].home.1 + 2.0 * sinf(angle),
            );
            let heading = angle + std::f32::consts::FRAC_PI_2;
            if self.bodies[k].next_place <= self.now {
                let b = &mut self.bodies[k];
                b.next_place += 0.5;
                b.stamp += 1;
                let (id, stamp) = (b.id, b.stamp);
                let q = facing(heading);
                let origin = Vec3::new(x, y, ground(&self.app, x, y));
                self.send(
                    10,
                    &m::MovementPositionEvent {
                        id,
                        position: m::PositionPack {
                            flags: m::position_flags::IS_GROUNDED
                                | m::position_flags::ORIENTATION_HAS_NO_X
                                | m::position_flags::ORIENTATION_HAS_NO_Y,
                            origin: Origin {
                                objcell_id: cell(x, y),
                                origin: origin.into(),
                            },
                            orientation: q,
                            instance_timestamp: 1,
                            position_timestamp: stamp,
                            ..Default::default()
                        },
                    },
                );
            }
            if self.bodies[k].next_motion <= self.now {
                let wait = f64::from(self.rolls.between(0.8, 1.8));
                let act = self.rolls.below(4);
                let b = &mut self.bodies[k];
                b.next_motion = self.now + wait;
                b.stamp += 1;
                b.running = !b.running;
                let (id, stamp, monster, running) = (b.id, b.stamp, b.monster, b.running);
                let style = if monster { HAND_COMBAT } else { MAGIC };
                let mut state = m::InterpretedMotionState {
                    current_style: Some(style),
                    ..Default::default()
                };
                if running {
                    state.forward_command = Some(RUN);
                    state.forward_speed = Some(1.2);
                } else if monster {
                    state.forward_command = Some(READY);
                    state.actions.push(m::MotionAction {
                        command_index: ATTACKS[act % 3],
                        stamp_and_autonomy: stamp & 0x7FFF,
                        speed: 1.0,
                    });
                } else {
                    state.forward_command = Some(CASTS[act]);
                }
                let movement = m::MovementSetObjectMovement::encode_movement(&m::MovementBuffer {
                    movement_timestamp: stamp,
                    server_control_timestamp: 1,
                    autonomous: false,
                    body: m::MovementBody {
                        current_style: style,
                        interpreted: Some(state),
                        ..Default::default()
                    },
                })
                .expect("a motion");
                self.send(
                    10,
                    &m::MovementSetObjectMovement {
                        id,
                        instance_sequence: 1,
                        movement,
                    },
                );
                if !monster && !running {
                    let sender_name = format!("Defender {}", id.0 & 0xFF);
                    self.send(
                        9,
                        &pyreal_protocol::comms::CommunicationHearSpeech {
                            message: "Zojak Quafeth".into(),
                            sender_name,
                            sender_id: id,
                            text_type: 0x11,
                        },
                    );
                }
            }
        }
    }

    /// The server says `id` stands at `x`, `y`.
    fn stand(&mut self, id: ObjectId, x: f32, y: f32, stamp: u16) {
        let origin = Vec3::new(x, y, ground(&self.app, x, y));
        self.send(
            10,
            &m::MovementPositionEvent {
                id,
                position: m::PositionPack {
                    flags: m::position_flags::IS_GROUNDED,
                    origin: Origin {
                        objcell_id: cell(x, y),
                        origin: origin.into(),
                    },
                    orientation: facing(0.0),
                    instance_timestamp: 1,
                    position_timestamp: stamp,
                    ..Default::default()
                },
            },
        );
    }

    /// Combat lines at the event's rate, about 400 a minute, and the target's health.
    fn chat(&mut self) {
        while self.next_chat <= self.now {
            self.next_chat += 0.15;
            let n = self.rolls.below(900);
            self.send(
                9,
                &pyreal_protocol::comms::CommunicationTextboxString {
                    text: format!("You scorch Fire Elemental for {n} points with Flame Bolt VI."),
                    text_type: 0x07,
                },
            );
        }
    }

    /// The server's part of one frame, then the client's.
    fn step(&mut self) -> Row {
        self.now += HEADLESS_STEP;
        if !self.bodies.is_empty() {
            self.moves();
            self.chat();
        }
        self.spells();
        let began = std::time::Instant::now();
        assert!(self.app.frame());
        #[allow(clippy::cast_possible_truncation)]
        let whole = (began.elapsed().as_secs_f64() * 1000.0) as f32;
        let work = self
            .app
            .renderer()
            .present_costs()
            .and_then(|c| c.work)
            .unwrap_or_default();
        Row {
            cpu: whole - work.gpu_wait_ms,
            steps: self.app.step_seconds().map(|s| s * 1000.0),
            wait: work.gpu_wait_ms,
            sync: work.sync_ms,
            render: work.render_ms,
            upload: work.upload_ms,
        }
    }

    fn frames(&mut self, n: usize) -> Vec<Row> {
        (0..n).map(|_| self.step()).collect()
    }
}

/// A frame's times, ms: the processor's whole, each step's, and the drawing's parts.
struct Row {
    cpu: f32,
    steps: [f32; STEP_COLUMNS.len()],
    wait: f32,
    sync: f32,
    render: f32,
    upload: f32,
}

fn report(name: &str, event: &Event, rows: &[Row]) {
    let line = |what: &str, of: &dyn Fn(&Row) -> f32| {
        let mut v: Vec<f32> = rows.iter().map(of).collect();
        v.sort_by(f32::total_cmp);
        let (mid, high, most) = (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]);
        if most >= 0.1 {
            println!("{name},{what},{mid:.2},{high:.2},{most:.2}");
        }
    };
    let bridge = event.app.renderer().bridge.as_ref();
    println!(
        "{name}: {} spells in the air, {} just spent, {} objects drawn",
        event.flying.len(),
        event.spent.len(),
        bridge.map_or(0, |b| b.counts.objects)
    );
    let s = event.app.objects().physics.stats;
    println!(
        "{name}: placed {}, not placed {} times, {} with no place now",
        s.moved,
        s.unplaced,
        event
            .flying
            .iter()
            .chain(&event.spent)
            .filter(|b| event.app.objects().physics.is_lost(b.id))
            .count()
    );
    println!("scene,what,median_ms,p95_ms,worst_ms");
    line("processor", &|r| r.cpu);
    for (k, step) in STEP_COLUMNS.iter().enumerate() {
        line(step, &|r| r.steps[k]);
    }
    line("draw: scene sync", &|r| r.sync);
    line("draw: render call", &|r| r.render);
    line("draw: uploads", &|r| r.upload);
    line("graphics wait", &|r| r.wait);
}

/// The messages reach the world: the crowd stands where the server says, a spell flies, hits and
/// goes, and as many as asked for stay in the air.
#[test]
fn an_events_spells_fly_hit_and_go() {
    let _gpu = gpu_lock();
    let mut event = Event::new();
    event.crowd(4, 2);
    event.in_flight = 6;
    for _ in 0..60 {
        event.step();
    }
    let world = event.app.world_state().expect("a world");
    for b in &event.bodies {
        assert!(world.objects.contains_key(&b.id), "{:?} came", b.id);
    }
    assert_eq!(event.flying.len(), 6);
    let bolt = &event.flying[0];
    assert!(world.objects.contains_key(&bolt.id), "a spell came");
    assert!(!event.spent.is_empty(), "spells hit");
    let first = event.spent[0].id;
    for _ in 0..180 {
        event.step();
    }
    let world = event.app.world_state().expect("a world");
    assert!(!world.objects.contains_key(&first), "a spent spell goes");
}

/// An object the client cannot place is tried again once a frame, however many messages the frame
/// brings, and stands as soon as the server says somewhere it can.
#[test]
fn a_crowds_messages_do_not_try_a_refused_object_again() {
    let _gpu = gpu_lock();
    let mut event = Event::new();
    let (refused, other) = (ObjectId(MONSTERS), ObjectId(MONSTERS + 1));
    let look = super::burst::dressed_bodies().swap_remove(0);
    let (x, y) = MIDDLE;
    let here = place(&event.app, x, y, 0.0, 0.0);
    let mut nowhere = here;
    nowhere.objcell_id = BLOCK << 16 | 0xFF00;
    for (id, at) in [(refused, nowhere), (other, here)] {
        let mut p = look.clone();
        p.physicsdesc.position = Some(at);
        event.create(id, p);
    }
    for _ in 0..5 {
        assert!(event.app.frame());
    }
    let physics = |e: &Event| {
        (
            e.app.objects().physics.stats.unplaced,
            e.app.objects().physics.is_lost(other),
        )
    };
    assert!(!physics(&event).1, "the other stands");
    let mut stamp = 0;
    let mut tries = |event: &mut Event, messages: u16| {
        for _ in 0..messages {
            stamp += 1;
            event.stand(other, x + 6.0 + f32::from(stamp) * 0.1, y, stamp);
        }
        let before = physics(event).0;
        assert!(event.app.frame());
        physics(event).0 - before
    };
    let quiet = tries(&mut event, 0);
    assert!(quiet > 0, "it is tried again");
    assert_eq!(tries(&mut event, 12), quiet, "and no more for the messages");
    event.stand(refused, x - 6.0, y, 1);
    assert!(event.app.frame());
    assert!(!event.app.objects().physics.is_lost(refused), "it stands");
}

/// The event's frames step by step: its empty land, its crowd, then the crowd under fire.
/// `PYREAL_EVENT` is "spells monsters players", `PYREAL_EVENT_PREFS` a preferences file,
/// `PYREAL_EVENT_SIZE` the window, `PYREAL_BASE_PACK` the pack and `PYREAL_EVENT_OUT` a folder for
/// a picture of each.
#[test]
#[ignore = "a timing bench: run under the quiet machine lock"]
fn bench_a_hundred_spells_over_a_crowd() {
    let _gpu = gpu_lock();
    let counts: Vec<u32> = std::env::var("PYREAL_EVENT")
        .unwrap_or_else(|_| "100 40 21".into())
        .split_whitespace()
        .map(|v| v.parse().expect("a count"))
        .collect();
    let out = std::env::var_os("PYREAL_EVENT_OUT").map(std::path::PathBuf::from);
    let picture = |event: &mut Event, name: &str| {
        if let Some(dir) = &out {
            let path = dir.join(format!("{name}.png"));
            event
                .app
                .renderer_mut()
                .capture_png(&path)
                .expect("a picture");
        }
    };
    let mut event = Event::new();
    let start = std::time::Instant::now();
    while event
        .app
        .renderer()
        .bridge
        .as_ref()
        .is_some_and(|b| b.arriving())
        || event.app.renderer().loader.pictures_waiting() > 0
    {
        assert!(start.elapsed().as_secs() < 60, "the land comes in");
        event.step();
    }
    event.frames(60);
    let rows = event.frames(90);
    report("land", &event, &rows);
    picture(&mut event, "land");
    event.crowd(counts[1], counts[2]);
    event.frames(120);
    let rows = event.frames(120);
    report("crowd", &event, &rows);
    picture(&mut event, "crowd");
    event.in_flight = usize::try_from(counts[0]).expect("a count");
    // Until as many spent spells wait to go as will.
    event.frames(200);
    let rows = event.frames(240);
    report("spells", &event, &rows);
    picture(&mut event, "spells");
}
