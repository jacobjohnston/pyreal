//! The sync after each of a frame's messages looks only at what the messages touched, and leaves
//! everything as a sync of every object does.

use std::sync::Arc;

use pyreal_client_net::client_session::SessionEvent;
use pyreal_dat::RetailDatStore;
use pyreal_primitives::{Frame, LocalTime, ObjectId, Position, Vec3};
use pyreal_protocol::Message;

use crate::objects::ObjectStream;
use crate::selection_geometry::SceneSelectionPhysics;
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
    /// The notices that found the selection's positions as they stood before the message.
    noticed: usize,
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
            stream: ObjectStream::with_store(Arc::clone(store)),
            counters: crate::world_objects::ObjectCounters::default(),
            stats: crate::world_step::StepCounters::default(),
            now: 1.0,
            whole,
            narrow: 0,
            noticed: 0,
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
        let at = self.ws.character.as_ref().expect("a body").position();
        let before = SceneSelectionPhysics::new(Some(&at), &self.stream);
        let noticed = &mut self.noticed;
        self.stream.apply_event_with_dispatch(
            &event,
            LocalTime(self.now),
            &mut |world, presences, _| {
                let now = SceneSelectionPhysics::of(Some(&at), presences, world);
                assert_eq!(
                    format!("{:?}", now.for_current_objects(world)),
                    format!("{:?}", before.for_current_objects(world)),
                );
                *noticed += 1;
            },
        );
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
                let d = s.driver.borrow();
                let body = self.stream.physics.handle(*id).and_then(|h| world.get(h));
                let all = (
                    self.stream.presence(*id),
                    self.stream.world.physics(*id),
                    (&s.position, &s.state, &s.parent, s.radius, s.height),
                    body.map(|b| (b.position, b.cell, b.velocity())),
                    (&d.target, d.target_updates, &d.last_target_info),
                    (o.selectable, o.wire_state, &d.env),
                );
                (*id, format!("{all:?}"))
            })
            .collect()
    }
}

/// Both worlds hold the same; how many objects they hold.
fn same([narrow, whole]: &[Holtburg; 2], what: &str) -> usize {
    let (a, b) = (narrow.state(), whole.state());
    assert_eq!(a.len(), b.len(), "{what}");
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a, b, "{what}");
    }
    a.len()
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
    use pyreal_protocol::movement::MovementVectorUpdate;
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
    macro_rules! send {
        ($m:expr) => {{
            let m = $m;
            for w in &mut worlds {
                w.message(&m);
            }
            compared += same(&worlds, &format!("{m:?}"));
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
        send!(put(monster(old), 1, to));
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
        compared += same(&worlds, "after the round's frames");
    }
    assert!(
        worlds[0].narrow > 40,
        "{} syncs looked at the touched objects alone",
        worlds[0].narrow
    );
    assert_eq!(worlds[1].narrow, 0);
    assert!(compared > 1000, "{compared} objects compared");
}

/// A message putting `id` down at `to`.
fn put(id: ObjectId, stamp: u16, to: Position) -> pyreal_protocol::movement::MovementPositionEvent {
    use pyreal_protocol::movement::{position_flags, MovementPositionEvent, PositionPack};
    MovementPositionEvent {
        id,
        position: PositionPack {
            flags: position_flags::IS_GROUNDED,
            origin: pyreal_protocol::types::Origin {
                objcell_id: to.cell.0,
                origin: to.frame.origin.into(),
            },
            orientation: to.frame.rotation.into(),
            instance_timestamp: 1,
            position_timestamp: stamp,
            ..PositionPack::default()
        },
    }
}

/// A message walking `id` to `target`, last known at `at`.
fn walk(
    id: ObjectId,
    stamp: u16,
    target: ObjectId,
    at: Position,
) -> impl Message + std::fmt::Debug {
    use pyreal_protocol::movement::{
        movement_type, MoveToArm, MovementBody, MovementBuffer, MovementParameters,
        MovementSetObjectMovement,
    };
    let to = MovementBody::encode_move_to(&MoveToArm::MoveToObject {
        target,
        origin: pyreal_protocol::types::Origin {
            objcell_id: at.cell.0,
            origin: at.frame.origin.into(),
        },
        params: MovementParameters::MoveTo {
            bitfield: MovementParameters::DEFAULT_BITFIELD,
            distance_to_object: 0.6,
            min_distance: 0.0,
            fail_distance: f32::MAX,
            speed: 1.0,
            walk_run_threshold: MovementParameters::DEFAULT_WALK_RUN_THRESHOLD,
            desired_heading: 0.0,
        },
        run_rate: 1.0,
    });
    let buf = MovementBuffer {
        movement_timestamp: stamp,
        server_control_timestamp: stamp,
        autonomous: false,
        body: MovementBody {
            movement_type: movement_type::MOVE_TO_OBJECT,
            unhandled: to,
            ..MovementBody::default()
        },
    };
    MovementSetObjectMovement {
        id,
        instance_sequence: 1,
        movement: MovementSetObjectMovement::encode_movement(&buf).expect("the walk encodes"),
    }
}

/// Armed monsters walk to one another, to the player and to a weapon in a hand, and are deleted,
/// their weapons, their walkers and those they walk to left behind.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_deletion_after_a_message_leaves_what_a_whole_sync_does() {
    use pyreal_protocol::objects::{InventoryPickupEvent, ItemDeleteObject};
    use pyreal_protocol::types::physicsdesc::{flags, PhysicsEventStamp};

    const DRUDGE: (u32, Option<u32>) = (0x0200_07DD, Some(0x0900_0007));
    const ARROW: (u32, Option<u32>) = (0x0200_0124, None);
    const MONSTER: u32 = 0x0000_0408;
    const RIGHT_HAND: u32 = 1;

    let store = Arc::new(pyreal_dat::testing::open_store().expect("the retail dats"));
    let mut worlds = [Holtburg::new(&store, false), Holtburg::new(&store, true)];
    for w in &mut worlds {
        for _ in 0..10 {
            w.frame();
        }
    }
    let at = worlds[0].ws.character.as_ref().expect("a body").position();
    #[allow(clippy::cast_precision_loss)]
    let spot = |k: u32| {
        let o = at.frame.origin;
        let to = Vec3::new(
            o.x + (k % 4) as f32 * 1.5 - 2.0,
            o.y + 2.0 + (k / 4) as f32 * 1.5,
            o.z,
        );
        Position::new(at.cell, Frame::new(to, at.frame.rotation))
    };
    let monster = |k: u32| ObjectId(0x8000_0100 + k);
    let weapon = |k: u32| ObjectId(0x8000_0300 + k);
    let updates = |w: &Holtburg, id: ObjectId| w.ws.objects[&id].sim.driver.borrow().target_updates;
    macro_rules! send {
        ($m:expr) => {{
            let m = $m;
            for w in &mut worlds {
                w.message(&m);
            }
            same(&worlds, &format!("{m:?}"));
        }};
    }
    macro_rules! frames {
        ($n:expr) => {{
            for w in &mut worlds {
                for _ in 0..$n {
                    w.frame();
                }
            }
            same(&worlds, "after the frames");
        }};
    }
    let make = |k: u32| create(monster(k), DRUDGE, spot(k), None, MONSTER);
    let arm = |k: u32| {
        let mut held = create(weapon(k), ARROW, spot(k), None, 0);
        let d = &mut held.0.physicsdesc;
        d.bitfield = (d.bitfield & !flags::POSITION) | flags::PARENT;
        d.position = None;
        d.parent = Some((monster(k), RIGHT_HAND));
        held
    };
    let delete = |id: ObjectId| ItemDeleteObject {
        id,
        instance_sequence: 1,
    };
    for k in 0..8 {
        send!(make(k));
        send!(arm(k));
    }
    send!(create(weapon(9), ARROW, spot(9), None, 0));
    frames!(2);
    let held = worlds[0].ws.objects[&weapon(5)].sim.parent;
    assert_eq!(held.map(|(holder, _)| holder), Some(monster(5)));

    let player = worlds[0].stream.player().unwrap_or(ObjectId(0x5000_0001));
    // One picked up stands nowhere: a walk to it is owed its first update until it is put down
    // again, some messages later.
    send!(InventoryPickupEvent {
        id: weapon(9),
        timestamps: PhysicsEventStamp {
            instance: 1,
            event: 1,
        },
    });
    send!(walk(monster(0), 1, monster(1), spot(1)));
    send!(walk(monster(2), 1, monster(3), spot(3)));
    send!(walk(monster(4), 1, player, at));
    send!(walk(monster(6), 1, weapon(9), spot(9)));
    let before = updates(&worlds[0], monster(6));
    let narrow = worlds[0].narrow;
    // The target of one, a holder, a weapon, and a walker.
    send!(delete(monster(1)));
    send!(delete(monster(5)));
    send!(delete(weapon(4)));
    send!(delete(monster(2)));
    assert_eq!(updates(&worlds[0], monster(6)), before);
    send!(put(weapon(9), 2, spot(9)));
    assert_eq!(updates(&worlds[0], monster(6)), before + 1);
    assert_eq!(worlds[0].narrow, narrow + 5, "each looked at its own alone");
    assert_eq!(worlds[0].ws.objects[&weapon(5)].sim.parent, None);
    for id in [monster(1), monster(5), weapon(4), monster(2)] {
        assert!(!worlds[0].ws.objects.contains_key(&id), "{id:?}");
    }
    frames!(3);
    // One deleted twice over, and the last ones with their walkers under way.
    send!(delete(monster(3)));
    send!(delete(monster(3)));
    send!(walk(monster(7), 2, monster(0), spot(0)));
    send!(delete(monster(0)));
    send!(delete(weapon(9)));
    frames!(30);
    assert!(worlds[0].narrow > 20, "{} narrow syncs", worlds[0].narrow);
    assert!(worlds[0].noticed > 8, "{} notices", worlds[0].noticed);
    assert_eq!(worlds[1].narrow, 0);
}
