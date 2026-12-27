//! The sync after each of a frame's messages looks only at what the messages touched, and leaves
//! everything as a sync of every object does.

use std::sync::Arc;

use pyreal_client_net::client_session::SessionEvent;
use pyreal_dat::RetailDatStore;
use pyreal_primitives::{Frame, LocalTime, ObjectId, Position, Vec3};
use pyreal_protocol::Message;

use crate::objects::ObjectStream;
use crate::world_state::WorldState;

/// Holtburg with the player's body in it, synchronised after each message.
struct Holtburg {
    store: Arc<RetailDatStore>,
    cfg: crate::scene::SceneConfig,
    ws: WorldState,
    residency: crate::world_build::BlockResidency,
    stream: ObjectStream,
    counters: crate::world_objects::ObjectCounters,
    stats: crate::world_step::StepCounters,
    now: f64,
    /// Whether every sync looks at every object.
    whole: bool,
    /// The syncs that looked at the touched objects alone.
    narrow: usize,
}

impl Holtburg {
    fn new(store: &Arc<RetailDatStore>, whole: bool) -> Self {
        let cfg = crate::scene::SceneConfig {
            landblock: 0xA9B4,
            character: true,
            ..crate::scene::SceneConfig::default()
        };
        let (ws, residency) = crate::world_build::load(store, &cfg).expect("the world loads");
        Self {
            store: Arc::clone(store),
            cfg,
            ws,
            residency,
            stream: ObjectStream::new(),
            counters: crate::world_objects::ObjectCounters::default(),
            stats: crate::world_step::StepCounters::default(),
            now: 1.0,
            whole,
            narrow: 0,
        }
    }

    fn objects(&mut self) {
        if self.whole {
            self.stream.touched = crate::objects::Touched::default();
        }
        crate::world_objects::sync_objects(
            &mut self.ws,
            &self.store,
            &self.cfg,
            &mut self.stream,
            &mut self.counters,
            &mut crate::world_objects::NoAppearance,
        )
        .expect("the objects synchronise");
    }

    fn message<M: Message>(&mut self, m: &M) {
        let event = SessionEvent::WorldObject {
            opcode: M::OPCODE,
            body: pyreal_protocol::write_body(m).expect("the message encodes"),
        };
        self.stream.apply_event(&event, LocalTime(self.now));
        self.objects();
        self.narrow += usize::from(self.stream.touched.only().is_some());
        let world = &mut self.ws.character.as_mut().expect("a body").world;
        self.stream
            .sync_physics_after_message(&self.store, world, LocalTime(self.now));
    }

    fn frame(&mut self) {
        self.now += 1.0 / 30.0;
        self.objects();
        let world = &mut self.ws.character.as_mut().expect("a body").world;
        self.stream
            .sync_physics_at(&self.store, world, LocalTime(self.now));
        crate::world_step::update(
            &mut self.ws,
            &mut self.residency,
            &self.cfg,
            crate::camera::CameraInput::default(),
            crate::character::CharacterInput::default(),
            LocalTime(self.now),
            1.0 / 30.0,
            &mut self.stats,
        );
        self.residency.stream(&mut self.ws, &self.store, &self.cfg);
    }

    /// Every object as each table holds it.
    fn state(&self) -> Vec<(ObjectId, String)> {
        let world = &self.ws.character.as_ref().expect("a body").world;
        self.ws
            .objects
            .iter()
            .map(|(id, o)| {
                let s = &o.sim;
                let body = self.stream.physics.handle(*id).and_then(|h| world.get(h));
                let all = (
                    self.stream.presence(*id),
                    self.stream.world.physics(*id),
                    (&s.position, &s.state, &s.parent, s.radius, s.height),
                    body.map(|b| (b.position, b.cell, b.velocity())),
                );
                (*id, format!("{all:?}"))
            })
            .collect()
    }
}

/// A create of `id` with setup and motions `made`, `at` from the player, flying at `velocity`.
fn create(
    id: ObjectId,
    made: (u32, Option<u32>),
    at: Position,
    velocity: Option<Vec3>,
    state: u32,
) -> pyreal_protocol::objects::ItemCreateObject {
    use pyreal_protocol::types::{self, physicsdesc::flags};
    let mut bitfield = flags::POSITION | flags::SETUP;
    if made.1.is_some() {
        bitfield |= flags::MTABLE;
    }
    if velocity.is_some() {
        bitfield |= flags::VELOCITY;
    }
    pyreal_protocol::objects::ItemCreateObject(pyreal_protocol::objects::ObjectCreatePayload {
        id,
        physicsdesc: types::PhysicsDesc {
            bitfield,
            state,
            setup_id: Some(made.0),
            mtable_id: made.1,
            velocity: velocity.map(Into::into),
            position: Some(types::PositionWire {
                objcell_id: at.cell.0,
                frame: types::Frame {
                    origin: at.frame.origin.into(),
                    orientation: at.frame.rotation.into(),
                },
            }),
            timestamps: types::PhysicsTimestamps {
                instance: 1,
                ..types::PhysicsTimestamps::default()
            },
            ..types::PhysicsDesc::default()
        },
        ..Default::default()
    })
}

/// A wave of monsters made among bolts in flight, moved, hidden, spoken for and deleted, over
/// several frames: after each message both worlds hold the same.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_sync_after_a_message_leaves_what_a_whole_one_does() {
    use pyreal_protocol::movement::{
        position_flags, MovementPositionEvent, MovementVectorUpdate, PositionPack,
    };
    use pyreal_protocol::objects::{EffectsPlayScriptType, ItemDeleteObject, ItemSetState};
    use pyreal_protocol::types::physicsdesc::PhysicsEventStamp;

    const DRUDGE: (u32, Option<u32>) = (0x0200_07DD, Some(0x0900_0007));
    const ARROW: (u32, Option<u32>) = (0x0200_0124, None);
    const MONSTER: u32 = 0x0000_0408;
    const BOLT: u32 = 0x0002_8B48;

    let store = Arc::new(pyreal_dat::testing::open_store().expect("the retail dats"));
    let mut worlds = [Holtburg::new(&store, false), Holtburg::new(&store, true)];
    for w in &mut worlds {
        for _ in 0..10 {
            w.frame();
        }
    }
    let at = worlds[0].ws.character.as_ref().expect("a body").position();
    let off = |right: f32, ahead: f32, up: f32| {
        let o = at.frame.origin;
        let to = Vec3::new(o.x + right, o.y + ahead, o.z + up);
        Position::new(at.cell, Frame::new(to, at.frame.rotation))
    };
    let monster = |k: u32| ObjectId(0x8000_0100 + k);
    let bolt = |k: u32| ObjectId(0x8000_0200 + k);
    #[allow(clippy::cast_precision_loss)]
    let spot = |k: u32| off((k % 4) as f32 * 1.5 - 2.0, 2.0 + (k / 4) as f32 * 1.5, 0.0);
    let mut compared = 0;
    let mut same = |worlds: &[Holtburg; 2], what: &str| {
        let [narrow, whole] = worlds;
        let (a, b) = (narrow.state(), whole.state());
        assert_eq!(a.len(), b.len(), "{what}");
        for (a, b) in a.iter().zip(&b) {
            assert_eq!(a, b, "{what}");
        }
        compared += a.len();
    };
    macro_rules! send {
        ($m:expr) => {{
            let m = $m;
            for w in &mut worlds {
                w.message(&m);
            }
            same(&worlds, &format!("{m:?}"));
        }};
    }
    for round in 0..6u32 {
        for k in 0..4 {
            let id = round * 4 + k;
            let from = off(-3.0, 1.0 + 0.5 * k as f32, 1.2);
            let flight = Vec3::new(15.0, 0.0, 0.0);
            send!(create(bolt(id), ARROW, from, Some(flight), BOLT));
            send!(create(monster(id), DRUDGE, spot(id % 12), None, MONSTER));
        }
        let old = round * 2;
        let back = Vec3::new(-15.0, 0.0, 0.0);
        let to = spot((old + 5) % 12);
        send!(MovementPositionEvent {
            id: monster(old),
            position: PositionPack {
                flags: position_flags::IS_GROUNDED,
                origin: pyreal_protocol::types::Origin {
                    objcell_id: to.cell.0,
                    origin: to.frame.origin.into(),
                },
                orientation: to.frame.rotation.into(),
                instance_timestamp: 1,
                position_timestamp: 1,
                ..PositionPack::default()
            },
        });
        let stamp = PhysicsEventStamp {
            instance: 1,
            event: 1,
        };
        send!(ItemSetState {
            id: monster(old + 1),
            state: MONSTER | 0x4000,
            timestamps: stamp,
        });
        send!(MovementVectorUpdate {
            id: bolt(round * 4),
            velocity: Vec3::new(0.0, 8.0, 0.0).into(),
            omega: Vec3::ZERO.into(),
            timestamps: stamp,
        });
        send!(EffectsPlayScriptType {
            id: monster(old),
            script_type: 1,
            intensity: 1.0,
        });
        if round > 1 {
            send!(ItemDeleteObject {
                id: bolt(round * 4 - 8),
                instance_sequence: 1,
            });
            // Made again under its number, which may change more than it; then one that cannot.
            let mut again = create(
                bolt(round * 4 - 7),
                ARROW,
                off(3.0, 2.0, 1.2),
                Some(back),
                BOLT,
            );
            again.0.physicsdesc.timestamps.instance = 2;
            send!(again);
            send!(create(
                monster(100 + round),
                DRUDGE,
                spot(round),
                None,
                MONSTER
            ));
        }
        for w in &mut worlds {
            for _ in 0..3 {
                w.frame();
            }
        }
        same(&worlds, "after the round's frames");
    }
    assert!(
        worlds[0].narrow > 40,
        "{} syncs looked at the touched objects alone",
        worlds[0].narrow
    );
    assert_eq!(worlds[1].narrow, 0);
    assert!(compared > 1000, "{compared} objects compared");
}
