//! Watching a simulator run in the real client: the emulated server's world shown in a real
//! `App`, in a window or offscreen, at the run's own speed.
//!
//! # The design
//!
//! A scenario runs as it always does: its [`super::Sim`] steps the scripted world and the client
//! under test (a [`PluginRun`]: the real session, object stream, HUD and plugin host with the
//! automation engine), and nothing about the run changes when it is watched. The watcher is a
//! second client beside it, fed what the emulated server says, and it decides nothing.
//!
//! * **The transport** is the client's own: a socket-free endpoint ([`crate::replay::Peer`],
//!   the harness's shard) whose datagrams are framed, checksummed and fragmented as a shard's are,
//!   fed into the `App`'s real transport. Nothing binds and nothing leaves the process.
//! * **The session** is started as the screens before the world start one
//!   (`App::begin_session_on`): the shard names its world, lists the scenario's character, lets
//!   it in and describes it, then creates its body where the scenario starts it. The era's data
//!   files come from the scenario's name (`-2005`, `-1999`; End of Retail otherwise).
//! * **Each step** of the run ([`Watch::step`]), the server's events the run applied (tapped with
//!   [`PluginRun::tap_events`]) go to the `App` as they came: a game event in the ordered
//!   envelope, a world-object message on the object queue. What the scripted world holds outside
//!   events is turned into the messages a shard would send: a create for each object that comes
//!   onto the ground, a delete for each that leaves, a position event for each that moves, and a
//!   forced position for the character's body, so the `App` draws it where the run has it.
//! * **The speed** is the run's: [`super::Speed::Times`] keeps the run to the wall clock, and the
//!   `App` draws a frame whenever a sixtieth of a wall second has passed, so at 4× it shows four
//!   seconds of the run each second.
//!
//! The watcher draws with retail models where it knows one (a drudge, a corpse, a chest, a door,
//! a lever; a person for everyone else), since the scripted world names no setups. Its own
//! requests go nowhere: it is a window onto the run, not a player in it.
//!
//! It is dev-only: `cargo xtask sim --sim <scenario> --speed 4` runs the testkit's
//! `pyreal-watch`, and nothing in a release build depends on the testkit.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use pyreal_client::app::App;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_primitives::{ObjectId, Position};
use pyreal_protocol::movement::{MovementPositionEvent, PositionPack};
use pyreal_protocol::objects::{ItemCreateObject, ItemDeleteObject, ObjectCreatePayload};
use pyreal_protocol::types::physicsdesc::{flags as pflags, PhysicsTimestamps};
use pyreal_protocol::types::{Origin, PositionWire, PublicWeenieDesc};
use pyreal_rules::weenie::{bitfield, item_type};

use super::world::World;
use crate::plugins::{PluginRun, ScriptedObject};
use crate::replay::{Peer, OBJECT_QUEUE};

/// Who watches a run, step by step.
pub trait Watch {
    /// One step of the run at `now`: the scripted world, and the server's events applied in it.
    fn step(&mut self, run: &PluginRun, world: &World, events: &[SessionEvent], now: f64);
}

/// A shared [`Watch`], carried by [`super::Pace`].
#[derive(Clone)]
pub struct WatchRef(pub Rc<RefCell<dyn Watch>>);

impl std::fmt::Debug for WatchRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

/// How the watcher's client is made.
#[derive(Debug, Clone)]
pub struct Options {
    /// The scenario, for its era.
    pub scenario: String,
    /// Offscreen, with no window.
    pub headless: bool,
    pub width: u32,
    pub height: u32,
    /// A picture of the client written at this many seconds of the run.
    pub capture: Option<(f64, PathBuf)>,
}

/// The models the watcher draws things with, by what they are.
mod setup {
    pub const PERSON: u32 = 0x0200_0001;
    pub const DRUDGE: u32 = 0x0200_0034;
    pub const CORPSE: u32 = 0x0200_037A;
    pub const CHEST: u32 = 0x0200_007C;
    pub const DOOR: u32 = 0x0200_024F;
    pub const LEVER: u32 = 0x0200_04B5;
}

/// A sixtieth of a second: how often the client draws.
const FRAME: Duration = Duration::from_micros(16_667);

/// How far a thing moves before the client is told, metres.
const MOVED: f32 = 0.05;

/// The longest the run waits for the client to come out of the login's portal space.
const LOGIN_WAIT: Duration = Duration::from_secs(20);

/// Seconds of the client's own clock after the login's portal space ends before the run goes
/// on: its "In Portal Space" line has gone from the top of the screen (shown four seconds).
const NOTICE_GONE: f64 = 4.5;

/// Seconds of the run between the shard's keep-alives.
const KEEP_ALIVE: f64 = 20.0;

/// The account the watcher's session is named with.
const ACCOUNT: &str = "bot-sim-watch";

/// The real client watching a run. See the module docs.
pub struct Viewer {
    app: App,
    opts: Options,
    peer: Option<Peer>,
    /// The ground objects the client knows, and where it was last told each stands.
    shown: BTreeMap<u32, Position>,
    /// Each object's position stamp, and the character's forced-position stamp.
    stamps: BTreeMap<u32, u16>,
    forced: u16,
    last_frame: Instant,
    next_keep_alive: f64,
    captured: bool,
}

impl std::fmt::Debug for Viewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Viewer")
            .field("opts", &self.opts)
            .field("shown", &self.shown.len())
            .finish_non_exhaustive()
    }
}

impl Viewer {
    /// The client, up with its interface and waiting for a world.
    ///
    /// # Errors
    /// When the client does not start (no data files, no graphics device).
    pub fn new(opts: Options) -> Result<Self, String> {
        // A settings folder of its own, with the keys chosen: no first-run question over the run.
        let settings = std::env::temp_dir().join("pyreal-sim-watch");
        std::fs::create_dir_all(&settings).map_err(|e| e.to_string())?;
        std::fs::write(settings.join("horizon.txt"), "key-layout=Modern\n")
            .map_err(|e| e.to_string())?;
        let cfg = pyreal_client_runtime::config::Config {
            headless: opts.headless,
            connect: false,
            sound: false,
            ui: true,
            width: opts.width,
            height: opts.height,
            dat_dir: pyreal_dat::testing::dat_dir(),
            preferences_file: settings.join("prefs.ini"),
            ..pyreal_client_runtime::config::Config::default()
        };
        let mut app = App::new(cfg).map_err(|e| e.to_string())?;
        app.start_shell().map_err(|e| e.to_string())?;
        app.defer_static_scene(pyreal_client_runtime::scene::SceneConfig {
            character: true,
            ..pyreal_client_runtime::scene::SceneConfig::default()
        });
        Ok(Self {
            app,
            opts,
            peer: None,
            shown: BTreeMap::new(),
            stamps: BTreeMap::new(),
            forced: 0,
            last_frame: Instant::now(),
            next_keep_alive: 0.0,
            captured: false,
        })
    }

    /// The session's start: the era's data files, by the scenario's name.
    fn start(&self) -> pyreal_client_runtime::app::SessionStart {
        let (classic, world) = if self.opts.scenario.ends_with("-1999") {
            (
                pyreal_dat::testing::launch_dat_dir(),
                vec![("era".into(), "launch".into())],
            )
        } else if self.opts.scenario.ends_with("-2005") {
            (
                pyreal_dat::testing::classic_dat_dir(),
                vec![("era".into(), "infiltration".into())],
            )
        } else {
            (None, Vec::new())
        };
        pyreal_client_runtime::app::SessionStart {
            host: "127.0.0.1".into(),
            port: crate::replay::PORT,
            account: ACCOUNT.into(),
            password: "unused".into(),
            dat_dir: pyreal_dat::testing::dat_dir(),
            classic_dat_dir: classic,
            world,
            plugin_policy: None,
            plugin_policy_source: None,
        }
    }

    /// The session begun, the character listed, let in and described, and its body made where
    /// the run starts it.
    fn begin(&mut self, run: &PluginRun, world: &World) -> Result<Peer, String> {
        let me = ObjectId(run.player_id());
        let start = self.start();
        let mut peer = Peer::begin_on_app(&mut self.app, me, &start)?;
        let blob = |m: &dyn Fn() -> Result<Vec<u8>, pyreal_protocol::MessageError>| {
            m().map_err(|e| format!("a login message did not encode: {e:?}"))
        };
        peer.send(
            &mut self.app,
            9,
            blob(&|| {
                pyreal_protocol::write_blob(&pyreal_protocol::login::LoginWorldInfo {
                    connections: 1,
                    max_connections: 100,
                    world_name: "Bot simulator".into(),
                })
            })?,
        );
        peer.send(
            &mut self.app,
            9,
            blob(&|| {
                pyreal_protocol::write_blob(&pyreal_protocol::login::LoginCharacterSet {
                    status: 0,
                    characters: vec![pyreal_protocol::login::CharacterIdentity {
                        gid: me,
                        name: world.me.name.clone(),
                        seconds_greyed_out: 0,
                    }],
                    deleted: vec![],
                    num_allowed_characters: 5,
                    account: ACCOUNT.into(),
                    use_turbine_chat: 0,
                    has_throne_of_destiny: 0,
                })
            })?,
        );
        self.app.frame();
        self.app
            .replay_network_mut()
            .ok_or("the session has no endpoint")?
            .session
            .enter_world(me, ACCOUNT);
        self.app.frame();
        peer.send(
            &mut self.app,
            9,
            blob(&|| {
                pyreal_protocol::write_blob(&pyreal_protocol::login::LoginEnterGameServerReady)
            })?,
        );
        self.app.frame();
        let module = pyreal_protocol::login::PlayerModule {
            spell_bars: vec![Vec::new()],
            spell_filters: pyreal_protocol::login::PlayerModule::DEFAULT_SPELL_FILTERS,
            options: pyreal_client_model::player::options::DEFAULT_OPTIONS,
            options2: pyreal_client_model::player::options::DEFAULT_OPTIONS2,
            option_flags: pyreal_protocol::login::player_module_flags::SPELLBOOK_FILTERS
                | pyreal_protocol::login::player_module_flags::CHARACTER_OPTIONS_2,
            ..pyreal_protocol::login::PlayerModule::default()
        };
        peer.send(
            &mut self.app,
            9,
            blob(&|| {
                pyreal_protocol::write_blob(&pyreal_protocol::login::LoginPlayerDescription {
                    qualities: qualities(world),
                    player_module: module.clone(),
                    ..pyreal_protocol::login::LoginPlayerDescription::default()
                })
            })?,
        );
        let at = run
            .places()
            .player
            .ok_or("the run has no place for its character")?;
        let body = create(
            me.0,
            &world.me.name,
            item_type::CREATURE,
            bitfield::PLAYER,
            0,
            setup::PERSON,
            &at,
        );
        peer.send(&mut self.app, OBJECT_QUEUE, body);
        peer.send(
            &mut self.app,
            OBJECT_QUEUE,
            blob(&|| {
                pyreal_protocol::write_blob(&pyreal_protocol::objects::LoginCreatePlayer {
                    player_id: me,
                })
            })?,
        );
        peer.set_clock(&mut self.app, 0.0);
        // Through the login's portal space before the run goes on: the client tells the
        // character's place, the world around it loads, and the tunnel ends.
        let waited = Instant::now();
        let mut ts = 2;
        let mut out_since: Option<f64> = None;
        while waited.elapsed() < LOGIN_WAIT
            && out_since.is_none_or(|t| self.app.clock().local_time - t < NOTICE_GONE)
        {
            ts += 1;
            if let Ok(b) = pyreal_protocol::write_blob(&MovementPositionEvent {
                id: me,
                position: pack(&at, ts, ts),
            }) {
                peer.send(&mut self.app, OBJECT_QUEUE, b);
            }
            self.app.frame();
            let now = self.app.clock().local_time;
            let tunnel = self.app.teleport.portal_look(now).is_some();
            out_since = if tunnel || self.app.world.is_none() {
                None
            } else {
                out_since.or(Some(now))
            };
        }
        self.stamps.insert(me.0, ts);
        self.forced = ts;
        self.shown.insert(me.0, at);
        Ok(peer)
    }

    /// The model the watcher draws `o` with.
    fn setup_of(o: &ScriptedObject) -> u32 {
        if o.bitfield & bitfield::CORPSE != 0 {
            setup::CORPSE
        } else if o.door.is_some() {
            setup::DOOR
        } else if o.opens.is_some() || o.name.contains("Lever") || o.name.contains("Plate") {
            setup::LEVER
        } else if o.obj_type & item_type::CREATURE != 0 {
            if o.name.contains("Drudge") {
                setup::DRUDGE
            } else {
                setup::PERSON
            }
        } else if o.obj_type & item_type::CONTAINER != 0 {
            setup::CHEST
        } else {
            0
        }
    }

    /// What changed on the ground since the last step, told as a shard tells it.
    fn sync_ground(&mut self, run: &PluginRun) {
        let Some(peer) = self.peer.as_mut() else {
            return;
        };
        let me = run.player_id();
        let places = &run.places().objects;
        let objects: BTreeMap<u32, &ScriptedObject> = run
            .scripted_objects()
            .iter()
            .filter(|o| o.id != me && o.container.is_none())
            .map(|o| (o.id, o))
            .collect();
        let gone: Vec<u32> = self
            .shown
            .keys()
            .copied()
            .filter(|id| !objects.contains_key(id) || !places.contains_key(id))
            .collect();
        for id in gone {
            self.shown.remove(&id);
            if let Ok(b) = pyreal_protocol::write_blob(&ItemDeleteObject {
                id: ObjectId(id),
                instance_sequence: 1,
            }) {
                peer.send(&mut self.app, OBJECT_QUEUE, b);
            }
        }
        for (id, o) in objects {
            let Some(at) = places.get(&id) else { continue };
            match self.shown.get(&id) {
                None => {
                    let body = create(
                        id,
                        &o.name,
                        o.obj_type,
                        o.bitfield,
                        o.class,
                        Self::setup_of(o),
                        at,
                    );
                    peer.send(&mut self.app, OBJECT_QUEUE, body);
                    self.shown.insert(id, *at);
                }
                Some(was) if moved(was, at) => {
                    let ts = self.stamps.entry(id).or_insert(1);
                    *ts = ts.wrapping_add(1);
                    if let Ok(b) = pyreal_protocol::write_blob(&MovementPositionEvent {
                        id: ObjectId(id),
                        position: pack(at, *ts, 0),
                    }) {
                        peer.send(&mut self.app, OBJECT_QUEUE, b);
                    }
                    self.shown.insert(id, *at);
                }
                Some(_) => {}
            }
        }
        // The character's body, forced to where the run has it.
        if let Some(at) = run.places().player {
            if self.shown.get(&me).is_none_or(|was| moved(was, &at)) {
                self.forced = self.forced.wrapping_add(1);
                let ts = self.stamps.entry(me).or_insert(1);
                *ts = ts.wrapping_add(1);
                if let Ok(b) = pyreal_protocol::write_blob(&MovementPositionEvent {
                    id: ObjectId(me),
                    position: pack(&at, *ts, self.forced),
                }) {
                    peer.send(&mut self.app, OBJECT_QUEUE, b);
                }
                self.shown.insert(me, at);
            }
        }
    }

    /// The server's events, as they came: game events in the ordered envelope, world-object
    /// messages on the object queue.
    fn forward(&mut self, events: &[SessionEvent]) {
        let Some(peer) = self.peer.as_mut() else {
            return;
        };
        for e in events {
            match e {
                // A message that is no game event (a vital's update) goes as it is.
                SessionEvent::UiEvent { opcode, blob }
                    if !pyreal_protocol::events::is_game_event(*opcode) =>
                {
                    peer.send(&mut self.app, crate::replay::ORDERED_QUEUE, blob.clone());
                }
                SessionEvent::UiEvent { blob, .. } => {
                    let mut b = Vec::with_capacity(blob.len() + 12);
                    b.extend_from_slice(&0xF7B0_u32.to_le_bytes());
                    b.extend_from_slice(&[0; 8]);
                    b.extend_from_slice(blob);
                    peer.replay_blob(&mut self.app, b);
                }
                SessionEvent::WorldObject { opcode, body } => {
                    let mut b = opcode.0.to_le_bytes().to_vec();
                    b.extend_from_slice(body);
                    peer.send(&mut self.app, OBJECT_QUEUE, b);
                }
                _ => {}
            }
        }
    }
}

impl Watch for Viewer {
    fn step(&mut self, run: &PluginRun, world: &World, events: &[SessionEvent], now: f64) {
        if self.peer.is_none() {
            match self.begin(run, world) {
                Ok(p) => self.peer = Some(p),
                Err(e) => {
                    eprintln!("the watcher's session did not start: {e}");
                    return;
                }
            }
        }
        self.forward(events);
        self.sync_ground(run);
        // The run's stance: the client under test's own choice, set on the watcher's model as it
        // changes, since the server's stance message names it by the animation table's index.
        let mode = run.world().combat.combat_mode;
        let shown = &mut self.app.probe_mut().objects_mut().world.combat.combat_mode;
        if *shown != mode {
            *shown = mode;
        }
        if now >= self.next_keep_alive {
            self.next_keep_alive = now + KEEP_ALIVE;
            if let Some(p) = self.peer.as_mut() {
                p.set_clock(&mut self.app, now);
            }
        }
        if self.last_frame.elapsed() >= FRAME {
            self.last_frame = Instant::now();
            self.app.frame();
        }
        if let Some((at, path)) = self.opts.capture.clone() {
            if !self.captured && now >= at {
                self.captured = true;
                // The frame drawn now, after the run's own moment.
                self.app.frame();
                match self.app.renderer_mut().capture_png(&path) {
                    Ok(()) => println!("wrote {} at {now:.1} s", path.display()),
                    Err(e) => eprintln!("the picture: {e}"),
                }
            }
        }
    }
}

/// The character's attributes and vitals as the run holds them: each vital's most as its starting
/// level over no attributes, so the client's bars read the run's numbers.
fn qualities(world: &World) -> pyreal_protocol::types::AcQualities {
    use pyreal_protocol::types::qualities::{
        attribute_cache_mask, quality_flags, AcQualities, Attribute, AttributeCache,
        SecondaryAttribute,
    };
    let vital = |i: usize| {
        let v = &world.me.vitals[i];
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let cur = v.cur.max(0.0) as u32;
        Some(SecondaryAttribute {
            attribute: Attribute {
                init_level: v.max,
                ..Attribute::default()
            },
            current_level: cur,
        })
    };
    let zero = Some(Attribute::default());
    AcQualities {
        flags: quality_flags::ATTRIBUTE_CACHE,
        has_health: 1,
        attribute_cache: Some(AttributeCache {
            flags: attribute_cache_mask::FULL,
            strength: zero,
            endurance: zero,
            quickness: zero,
            coordination: zero,
            focus: zero,
            self_: zero,
            health: vital(0),
            stamina: vital(1),
            mana: vital(2),
        }),
        ..AcQualities::default()
    }
}

/// Whether `b` is far enough from `a` to tell.
fn moved(a: &Position, b: &Position) -> bool {
    a.cell != b.cell || {
        let (d, e) = (a.frame.origin, b.frame.origin);
        (d.x - e.x).abs() > MOVED || (d.y - e.y).abs() > MOVED || (d.z - e.z).abs() > MOVED
    }
}

/// `at`'s place, as the protocol writes it.
fn vec3(at: &Position) -> pyreal_protocol::types::Vec3 {
    let o = at.frame.origin;
    pyreal_protocol::types::Vec3 {
        x: o.x,
        y: o.y,
        z: o.z,
    }
}

/// `at`'s heading, as the protocol writes it.
fn quat(at: &Position) -> pyreal_protocol::types::Quat {
    let q = at.frame.rotation;
    pyreal_protocol::types::Quat {
        w: q.w,
        x: q.x,
        y: q.y,
        z: q.z,
    }
}

/// `at` as a position event carries it.
fn pack(at: &Position, position_ts: u16, forced_ts: u16) -> PositionPack {
    PositionPack {
        flags: pyreal_protocol::movement::position_flags::IS_GROUNDED,
        origin: Origin {
            objcell_id: at.cell.0,
            origin: vec3(at),
        },
        orientation: quat(at),
        position_timestamp: position_ts,
        teleport_timestamp: 0,
        force_position_timestamp: forced_ts,
        instance_timestamp: 1,
        ..PositionPack::default()
    }
}

/// An object's create, standing at `at`, drawn with `setup` (none for 0).
fn create(
    id: u32,
    name: &str,
    obj_type: u32,
    bits: u32,
    class: u32,
    setup: u32,
    at: &Position,
) -> Vec<u8> {
    let mut physicsdesc = pyreal_protocol::types::PhysicsDesc {
        bitfield: pflags::POSITION,
        position: Some(PositionWire {
            objcell_id: at.cell.0,
            frame: pyreal_protocol::types::Frame {
                origin: vec3(at),
                orientation: quat(at),
            },
        }),
        timestamps: PhysicsTimestamps {
            instance: 1,
            ..PhysicsTimestamps::default()
        },
        ..pyreal_protocol::types::PhysicsDesc::default()
    };
    if setup != 0 {
        physicsdesc.bitfield |= pflags::SETUP;
        physicsdesc.setup_id = Some(setup);
    }
    let p = ObjectCreatePayload {
        id: ObjectId(id),
        objdesc: pyreal_protocol::types::ObjDesc::default(),
        physicsdesc,
        wdesc: PublicWeenieDesc {
            name: name.to_owned(),
            wcid: class.max(1),
            icon_id: 0x0600_1036,
            obj_type,
            bitfield: bits,
            ..PublicWeenieDesc::default()
        },
    };
    pyreal_protocol::write_blob(&ItemCreateObject(p)).unwrap_or_default()
}
