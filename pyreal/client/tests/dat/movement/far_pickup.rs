//! Pick Up on an item lying away from the player, through real `App` frames: the press sends the
//! `0x0019` pickup, and the server's `Plain` move-to (`0x1EE0F`, what Empyrean sends before a
//! pickup) walks the body to the item. Fixture: the recorded body on real terrain and a recorded
//! item's create placed on the ground beside it; the movement message is constructed. With
//! Horizon's Shift+F the Shift (walk key) release must not change the raw hold key before or during
//! that approach: the change would send a MoveToState, and Empyrean cancels the pickup on one.

use std::cell::RefCell;
use std::rc::Rc;

use crate::common::sim_app::{app_with_recorded_body as setup, frames, position};

use pyreal_animation::motion::HoldKey;
use pyreal_client::app::App;
use pyreal_client_model::Request;
use pyreal_client_net::client_session::testing::{Corpus, Direction};
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::actions::movement::action;
use pyreal_client_runtime::frame_hook::{FrameHook, HookFrame};
use pyreal_client_runtime::travel::{TravelAllow, TravelEvent, TravelRequest, TravelTarget};
use pyreal_primitives::{LocalTime, ObjectId, Position};
use pyreal_protocol::movement::{
    MoveToArm, MovementBody, MovementBuffer, MovementParameters, MovementSetObjectMovement,
};
use pyreal_protocol::objects::ItemCreateObject;
use pyreal_protocol::{Message, Opcode};

/// The flag word Empyrean's pickup move-to carries (`RetailMoveTo::Plain`).
const PLAIN: u32 = 0x1_EE0F;

/// A recorded item from the same capture, put on the ground `metres` east of the player.
fn item_on_the_ground(app: &mut App, metres: f32) -> (ObjectId, Position) {
    let corpus = Corpus::load("early-inventory-and-casting")
        .unwrap()
        .unwrap();
    let player = app.objects().player().unwrap();
    let mut create = corpus
        .blobs
        .iter()
        .filter(|r| r.dir == Direction::ServerToClient && r.opcode == Opcode::ITEM_CREATE_OBJECT.0)
        .map(|r| {
            ItemCreateObject::read(&mut pyreal_protocol::Reader::new(&r.payload[4..])).unwrap()
        })
        .find(|c| {
            c.0.id != player
                && c.0.wdesc.obj_type & pyreal_rules::weenie::item_type::CREATURE == 0
                && c.0.physicsdesc.setup_id.is_some()
        })
        .expect("a recorded item");
    let here = position(app);
    let mut there = here;
    there.frame.origin.x += metres;
    let pd = &mut create.0.physicsdesc;
    pd.parent = None;
    pd.movement = None;
    pd.bitfield &= !(pyreal_protocol::types::physicsdesc::flags::PARENT
        | pyreal_protocol::types::physicsdesc::flags::MOVEMENT);
    pd.bitfield |= pyreal_protocol::types::physicsdesc::flags::POSITION;
    pd.position = Some(pyreal_protocol::types::PositionWire {
        objcell_id: there.cell.0,
        frame: pyreal_protocol::types::Frame {
            origin: pyreal_protocol::types::Vec3 {
                x: there.frame.origin.x,
                y: there.frame.origin.y,
                z: there.frame.origin.z,
            },
            orientation: pyreal_protocol::types::Quat {
                w: 1.0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
    });
    create.0.wdesc.container_id = None;
    create.0.wdesc.wielder_id = None;
    create.0.wdesc.location = None;
    {
        use pyreal_protocol::types::weeniedesc::header;
        create.0.wdesc.header &= !(header::CONTAINER_ID | header::WIELDER_ID | header::LOCATION);
    }
    let id = create.0.id;
    let event = SessionEvent::WorldObject {
        opcode: Opcode::ITEM_CREATE_OBJECT,
        body: pyreal_protocol::write_body(&create).unwrap(),
    };
    app.probe_mut()
        .objects_mut()
        .apply_event(&event, LocalTime(2.0));
    app.probe_mut()
        .apply_interaction_events(std::slice::from_ref(&event));
    frames(app, 2);
    (id, there)
}

/// Select `item` and press Pick Up; returns the requests the press sent.
pub(super) fn press_pick_up(app: &mut App, item: ObjectId) -> Vec<Request> {
    app.probe_mut().objects_mut().world.selected = Some(item);
    app.inject_action(pyreal_client_runtime::actions::Action::begin(
        pyreal_client_contract::actions::mapped::SELECTION_PICK_UP,
    ));
    frames(app, 1);
    app.interaction().last_sent.clone()
}

/// The server's pickup approach, as Empyrean sends it for an item out of reach.
pub(super) fn server_approach(app: &mut App, item: ObjectId, at: Position) {
    approach(app, Some(item), at);
}

/// The server's walk to an object, or, as for a portal used, to a place with no object named.
fn approach(app: &mut App, item: Option<ObjectId>, at: Position) {
    let player = app.objects().player().unwrap();
    let presence = app.objects().presence(player).unwrap();
    let d = pyreal_animation::motion::MovementParameters::default();
    let origin = pyreal_protocol::types::Origin {
        objcell_id: at.cell.0,
        origin: pyreal_protocol::types::Vec3 {
            x: at.frame.origin.x,
            y: at.frame.origin.y,
            z: at.frame.origin.z,
        },
    };
    let params = MovementParameters::MoveTo {
        bitfield: PLAIN,
        distance_to_object: 0.6,
        min_distance: d.min_distance,
        fail_distance: d.fail_distance,
        speed: d.speed,
        walk_run_threshold: 15.0,
        desired_heading: d.desired_heading,
    };
    let run_rate = 1.0;
    let arm = match item {
        Some(target) => MoveToArm::MoveToObject {
            target,
            origin,
            params,
            run_rate,
        },
        None => MoveToArm::MoveToPosition {
            origin,
            params,
            run_rate,
        },
    };
    let message = MovementSetObjectMovement {
        id: player,
        instance_sequence: presence.instance,
        movement: MovementSetObjectMovement::encode_movement(&MovementBuffer {
            movement_timestamp: presence.movement_ts.wrapping_add(1),
            server_control_timestamp: presence.server_control_ts.wrapping_add(1),
            autonomous: false,
            body: MovementBody {
                current_style: 61, // NonCombat in the retail command_ids table.
                movement_type: if item.is_some() {
                    pyreal_protocol::movement::movement_type::MOVE_TO_OBJECT
                } else {
                    pyreal_protocol::movement::movement_type::MOVE_TO_POSITION
                },
                unhandled: MovementBody::encode_move_to(&arm),
                ..Default::default()
            },
        })
        .unwrap(),
    };
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: Opcode::MOVEMENT_SET_OBJECT_MOVEMENT,
            body: pyreal_protocol::write_body(&message).unwrap(),
        },
        LocalTime(3.0),
    );
}

fn sends_the_pickup(sent: &[Request], item: ObjectId) -> bool {
    sent.iter()
        .any(|r| matches!(r, Request::PutItemInContainer(m) if m.item == item))
}

pub(super) fn key(app: &mut App, action: pyreal_input::ActionId, start: bool) {
    app.input_manager_mut()
        .unwrap()
        .inject_action(pyreal_input::InputEvent {
            action,
            input_map: pyreal_input::InputMapId(4),
            toggle: pyreal_input::ToggleType::Hold,
            extent: 1.0,
            start,
            repeat_delta: 0,
            repeat_total: 0,
            from_key_down: start,
        });
    frames(app, 1);
}

fn shift(app: &mut App, start: bool) {
    key(app, action::TOGGLE_RUN_WALK, start);
}

fn hold_key(app: &App) -> HoldKey {
    character(app)
        .driver()
        .movement
        .interp
        .raw_state
        .current_holdkey
}

pub(super) fn character(app: &App) -> &pyreal_client_runtime::character::Character {
    app.world_state().unwrap().character.as_ref().unwrap()
}

/// The recorded body, steered by the player again (a step forward), and an item `metres` away.
pub(super) fn player_steered_with_item(metres: f32) -> (App, ObjectId, Position) {
    let mut app = setup();
    key(&mut app, action::MOVE_FORWARD, true);
    key(&mut app, action::MOVE_FORWARD, false);
    frames(&mut app, 30);
    assert!(!app.probe().movement_commands().lists.controlled_by_server);
    let (item, at) = item_on_the_ground(&mut app, metres);
    (app, item, at)
}

/// Walks the server's approach out and returns the body's level distance from the item then.
pub(super) fn walk_out(app: &mut App, at: &Position) -> f32 {
    frames(app, 600);
    let c = character(app);
    assert!(!c.is_moving_to());
    assert_eq!(c.stats.move_tos_failed, 0);
    let p = c.position();
    let mut level = *at;
    level.frame.origin.z = p.frame.origin.z;
    pyreal_animation::motion::moveto::distance(&p, &level)
}

#[test]
fn pick_up_on_a_far_item_walks_the_player_to_it() {
    let (mut app, item, at) = player_steered_with_item(15.0);
    let start = position(&app);
    let sent = press_pick_up(&mut app, item);
    assert!(
        sends_the_pickup(&sent, item),
        "the press sends the pickup: {sent:?}"
    );
    server_approach(&mut app, item, at);
    frames(&mut app, 1);
    assert!(
        character(&app).is_moving_to(),
        "the server's approach starts the walk"
    );
    let left = walk_out(&mut app, &at);
    let walked = pyreal_animation::motion::moveto::distance(&start, &position(&app));
    assert!(walked > 12.0, "the body walked to the item: {walked} m");
    assert!(left < 1.5, "the body stands at the item: {left} m away");
    app.shutdown();
}

#[test]
fn pick_up_on_a_near_item_sends_the_pickup_without_moving() {
    let (mut app, item, _) = player_steered_with_item(0.5);
    let start = position(&app);
    let sent = press_pick_up(&mut app, item);
    assert!(
        sends_the_pickup(&sent, item),
        "the press sends the pickup: {sent:?}"
    );
    frames(&mut app, 60);
    assert!(!character(&app).is_moving_to());
    assert!(pyreal_animation::motion::moveto::distance(&start, &position(&app)) < 0.05);
    app.shutdown();
}

/// Shift+F with Shift let go before the server's approach arrives (a far world) and with it let
/// go during the walk: the hold key stays put through the walk and takes the key's state when the
/// player steers again.
#[test]
fn shift_let_go_around_a_far_pick_up_does_not_cancel_the_approach() {
    for during_the_walk in [false, true] {
        let (mut app, item, at) = player_steered_with_item(15.0);
        let walking = hold_key(&app);
        shift(&mut app, true);
        let held = hold_key(&app);
        assert_ne!(
            held, walking,
            "Shift changes the hold key while the player steers"
        );
        let sent = press_pick_up(&mut app, item);
        assert!(sends_the_pickup(&sent, item));
        if !during_the_walk {
            shift(&mut app, false);
            assert_eq!(hold_key(&app), held, "let go before the approach arrives");
        }
        server_approach(&mut app, item, at);
        frames(&mut app, 3);
        assert!(character(&app).is_moving_to());
        let approach = hold_key(&app);
        if during_the_walk {
            shift(&mut app, false);
            assert_eq!(hold_key(&app), approach, "let go during the approach");
        }
        let left = walk_out(&mut app, &at);
        assert!(left < 1.5, "the body reached the item: {left} m away");
        // Standing still after the walk the server keeps control; the next step takes it back.
        key(&mut app, action::MOVE_FORWARD, true);
        assert_eq!(
            hold_key(&app),
            walking,
            "the walk key applies once the player steers"
        );
        key(&mut app, action::MOVE_FORWARD, false);
        app.shutdown();
    }
}

/// A pickup the server answers without a walk: the held-back key applies when the wait ends.
#[test]
fn shift_let_go_after_a_pick_up_with_no_approach_applies_after_the_wait() {
    let (mut app, item, _) = player_steered_with_item(0.5);
    let walking = hold_key(&app);
    shift(&mut app, true);
    let held = hold_key(&app);
    press_pick_up(&mut app, item);
    shift(&mut app, false);
    assert_eq!(hold_key(&app), held);
    const { assert!(pyreal_client_runtime::character::APPROACH_WAIT < 2.0) };
    frames(&mut app, 150);
    assert_eq!(hold_key(&app), walking);
    app.shutdown();
}

/// A control the player holds as they press, let go of during the server's walk (the run lock is
/// let go of by the walk itself): the walk goes on to the item, and the body stands there.
#[test]
fn a_movement_key_let_go_during_the_servers_walk_does_not_end_it() {
    use pyreal_animation::MotionCommand;
    for held in [action::MOVE_FORWARD, action::TURN_LEFT, action::AUTORUN] {
        let (mut app, item, at) = player_steered_with_item(15.0);
        key(&mut app, held, true);
        frames(&mut app, 5);
        let sent = press_pick_up(&mut app, item);
        assert!(sends_the_pickup(&sent, item), "{sent:?}");
        server_approach(&mut app, item, at);
        frames(&mut app, 5);
        assert!(character(&app).is_moving_to(), "{held:?}: the walk starts");
        if held != action::AUTORUN {
            key(&mut app, held, false);
        }
        frames(&mut app, 5);
        assert!(character(&app).is_moving_to(), "{held:?}: the walk goes on");
        let left = walk_out(&mut app, &at);
        assert!(left < 1.5, "{held:?}: {left} m from the item");
        let stands = position(&app);
        frames(&mut app, 60);
        let raw = character(&app).driver().movement.interp.raw_state.clone();
        assert_eq!(raw.forward_command, MotionCommand::READY, "{held:?}");
        assert_eq!(raw.turn_command, MotionCommand::NONE, "{held:?}");
        let moved = pyreal_animation::motion::moveto::distance(&stands, &position(&app));
        assert!(moved < 0.05, "{held:?}: moved {moved} m on");
        app.shutdown();
    }
}

/// Asks for a journey once, and keeps what the travel told.
#[derive(Debug, Default)]
struct Journeys {
    ask: Rc<RefCell<Option<TravelRequest>>>,
    told: Rc<RefCell<Vec<TravelEvent>>>,
}

impl FrameHook for Journeys {
    fn step(&mut self, frame: &mut HookFrame<'_>) {
        self.told
            .borrow_mut()
            .extend(frame.travel.events.iter().cloned());
        if let Some(r) = self.ask.borrow_mut().take() {
            frame.travel(r);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A journey west, RynthSuite's patrol say, and a pickup of an item to the east (private issue
/// 10): asked for during the server's walk to the item, or already under way when the player
/// presses, the journey sends nothing and takes no control back until the body is at the item,
/// then goes on to its end. To a portal the server's walk names its place alone.
#[test]
fn a_journey_stands_aside_for_the_servers_walk_to_an_item_and_then_goes_on() {
    for (under_way, portal) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut app, item, at) = player_steered_with_item(12.0);
        crate::common::sim_app::player_description(&mut app, "early-inventory-and-casting");
        app.clock = Box::new(pyreal_client_runtime::platform::clock::FixedStepClock::new(
            1.0 / 30.0,
        ));
        let hook = Journeys::default();
        let (ask, told) = (Rc::clone(&hook.ask), Rc::clone(&hook.told));
        app.install_frame_hook(Box::new(hook));
        app.probe_mut().mark_playable();
        app.travel.wait_for_plans = true;
        frames(&mut app, 2);
        let start = position(&app);
        let mut goal = start;
        goal.frame.origin.x -= 20.0;
        let go = TravelRequest::Go {
            id: 7,
            target: TravelTarget::Place(goal),
            allow: TravelAllow::default(),
        };
        if under_way {
            *ask.borrow_mut() = Some(go.clone());
            frames(&mut app, 45);
            let gone = start.frame.origin.x - position(&app).frame.origin.x;
            assert!(gone > 1.0, "the journey is under way: {gone} m");
        }
        let sent = press_pick_up(&mut app, item);
        assert!(sends_the_pickup(&sent, item), "{sent:?}");
        // The walk is a third of a second in coming.
        let moves = app.probe().position_reporter_stats().movement_events;
        frames(&mut app, 10);
        assert_eq!(
            app.probe().position_reporter_stats().movement_events,
            moves,
            "nothing sent before the walk comes, under way: {under_way}, portal: {portal}"
        );
        approach(&mut app, (!portal).then_some(item), at);
        frames(&mut app, 2);
        assert!(character(&app).is_moving_to(), "the server walks the body");
        if !under_way {
            *ask.borrow_mut() = Some(go);
        }
        let retakes = |app: &App| {
            app.probe()
                .movement_commands()
                .control_retakes_from_commands
        };
        let before = retakes(&app);
        for _ in 0..600 {
            frames(&mut app, 1);
            if !character(&app).is_moving_to() {
                break;
            }
        }
        let mut level = at;
        level.frame.origin.z = position(&app).frame.origin.z;
        let left = pyreal_animation::motion::moveto::distance(&position(&app), &level);
        assert!(
            left < 1.5,
            "{left} m from the item, under way: {under_way}, portal: {portal}"
        );
        assert_eq!(
            retakes(&app),
            before,
            "under way: {under_way}, portal: {portal}"
        );
        // The use's answer never comes here: the journey waits a second for it and goes on.
        for _ in 0..900 {
            frames(&mut app, 1);
            let ended = |e: &TravelEvent| {
                matches!(e, TravelEvent::Arrived { .. } | TravelEvent::Failed { .. })
            };
            if told.borrow().iter().any(ended) {
                break;
            }
        }
        assert!(
            told.borrow()
                .iter()
                .any(|e| matches!(e, TravelEvent::Arrived { id: 7, .. })),
            "the journey goes on to its end: {:?}",
            told.borrow()
        );
        app.shutdown();
    }
}

/// The server gave up on a pickup while the body still walks to it (a use's walk into a wall goes
/// on for good): once its answer is in, the journey waiting for that walk takes the controls.
#[test]
fn a_journey_goes_on_once_the_server_has_answered_though_its_walk_has_not_ended() {
    let (mut app, item, at) = player_steered_with_item(40.0);
    crate::common::sim_app::player_description(&mut app, "early-inventory-and-casting");
    app.clock = Box::new(pyreal_client_runtime::platform::clock::FixedStepClock::new(
        1.0 / 30.0,
    ));
    let hook = Journeys::default();
    let ask = Rc::clone(&hook.ask);
    app.install_frame_hook(Box::new(hook));
    app.probe_mut().mark_playable();
    app.travel.wait_for_plans = true;
    frames(&mut app, 2);
    let mut goal = position(&app);
    goal.frame.origin.x -= 20.0;
    *ask.borrow_mut() = Some(TravelRequest::Go {
        id: 7,
        target: TravelTarget::Place(goal),
        allow: TravelAllow::default(),
    });
    frames(&mut app, 45);
    let sent = press_pick_up(&mut app, item);
    assert!(sends_the_pickup(&sent, item), "{sent:?}");
    approach(&mut app, Some(item), at);
    frames(&mut app, 2);
    frames(&mut app, 60);
    assert!(character(&app).is_moving_to(), "the journey stands aside");
    app.probe_mut().objects_mut().world.request_lock.clear();
    frames(&mut app, 60);
    assert!(!character(&app).is_moving_to(), "the journey has the body");
    app.shutdown();
}
