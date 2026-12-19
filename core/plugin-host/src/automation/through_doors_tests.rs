//! Attack Through Doors on a scripted scene (RynthAi's `DoorTests.AttackThrough`): a body that
//! stays where it is put, a door 2 m east of it and a monster beyond, frames every 50 ms.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use pyreal_client_contract::UiRequest;
use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::{HookFrame, Places};
use pyreal_primitives::{ObjectId, Position};

use super::{pressed, ThroughDoors, Watch, AGAIN_SECS, AT_HAND, HOLD_MAX_SECS, SCAN_EVERY};
use crate::nav::Nav;
use crate::places;

const DOOR: ObjectId = ObjectId(0x7A00_0001);
const MONSTER: ObjectId = ObjectId(0x8000_0002);
const DT: f64 = 0.05;

#[derive(Debug)]
struct NoView;
impl pyreal_client_contract::GameView for NoView {}

/// The middle of a landblock well inside the world, metres from its corner.
const BASE: f64 = 100.0 * places::BLOCK + 96.0;

/// The outdoor place `x` metres east and `y` metres north of [`BASE`].
fn place(x: f64, y: f64) -> Position {
    let (gx, gy) = (BASE + x, BASE + y);
    places::from_coords(
        gy / places::UNIT - places::ORIGIN,
        gx / places::UNIT - places::ORIGIN,
        0.0,
    )
    .expect("inside the world")
}

/// The body, the objects and which of them stand open.
struct Scene {
    me: RefCell<Position>,
    objects: BTreeMap<ObjectId, Position>,
    open: RefCell<BTreeSet<ObjectId>>,
}

impl Places for Scene {
    fn player(&self) -> Option<Position> {
        Some(*self.me.borrow())
    }

    fn object(&self, id: ObjectId) -> Option<Position> {
        self.objects.get(&id).copied()
    }

    fn ethereal(&self, id: ObjectId) -> Option<bool> {
        self.objects
            .contains_key(&id)
            .then(|| self.open.borrow().contains(&id))
    }

    fn autorun(&self) -> bool {
        false
    }
}

/// A world with the door, a lever-only one when `lever`.
fn world(lever: bool) -> World {
    let mut world = World::new();
    let mut it = pyreal_client_model::Weenie::new(DOOR);
    it.pwd.name = "Door".into();
    it.pwd.bitfield = 0x1000;
    if lever {
        it.pwd.useability = Some(0x1);
    }
    it.valid = true;
    world.tables.weenies.insert(DOOR, it);
    world
}

/// The rig: Attack Through Doors on, the door `door` metres east and north of the body, the
/// monster 6 m east.
struct Rig {
    world: World,
    scene: Scene,
    nav: Nav,
    td: ThroughDoors,
    now: f64,
    /// The door's uses so far, and when each was.
    uses: Vec<f64>,
    /// The server says the door is locked after each use.
    locked: bool,
    /// The server opens the door at its first use.
    opens: bool,
    /// Chat lines said, and when.
    said: Vec<String>,
    said_at: Vec<f64>,
    /// Whether Auto-Combat was held, each frame.
    held: Vec<bool>,
}

impl Rig {
    fn new(door: (f64, f64)) -> Self {
        Self::with(door, false)
    }

    fn with(door: (f64, f64), lever: bool) -> Self {
        let objects = BTreeMap::from([(DOOR, place(door.0, door.1)), (MONSTER, place(6.0, 0.0))]);
        Self {
            world: world(lever),
            scene: Scene {
                me: RefCell::new(place(0.0, 0.0)),
                objects,
                open: RefCell::new(BTreeSet::new()),
            },
            nav: Nav::default(),
            td: ThroughDoors::default(),
            now: 0.0,
            uses: Vec::new(),
            locked: false,
            opens: false,
            said: Vec::new(),
            said_at: Vec::new(),
            held: Vec::new(),
        }
    }

    fn fight() -> Watch {
        Watch {
            on: true,
            running: true,
            fighting: true,
            walking: false,
            target: Some(MONSTER),
            since_landed: None,
        }
    }

    /// `secs` of frames every [`DT`]: the watch, then the navigation's own step, as a frame runs
    /// them; `each` changes the watch or the scene before each.
    fn run(&mut self, secs: f64, mut watch: Watch, mut each: impl FnMut(&mut Self, &mut Watch)) {
        let (view, table) = (NoView, CommandInterp::new());
        let end = self.now + secs;
        let mut used_last = false;
        while self.now < end - 1e-9 {
            self.now += DT;
            each(self, &mut watch);
            let said = [DOOR];
            let mut frame =
                HookFrame::new(&view, &self.world, &table, self.now, self.now, &[], &[])
                    .with_places(&self.scene);
            if self.locked && used_last {
                frame.locked = &said;
            }
            if let Some(line) = self.td.tick(watch, &mut self.nav, &mut frame) {
                self.said.push(line);
                self.said_at.push(self.now);
            }
            self.held.push(self.td.holds(self.now));
            let _ = self.nav.step(&mut frame);
            let out = frame.into_output();
            let n = out
                .requests
                .iter()
                .filter(|r| matches!(r, UiRequest::Use(o) if *o == DOOR))
                .count();
            used_last = n > 0;
            for _ in 0..n {
                self.uses.push(self.now);
                if self.opens {
                    self.scene.open.borrow_mut().insert(DOOR);
                }
            }
        }
    }

    fn holds(&self) -> bool {
        self.td.holds(self.now)
    }
}

#[test]
fn stuck_in_a_fight_the_door_in_the_way_is_opened_and_combat_holds_till_then() {
    let mut r = Rig::new((2.0, 0.0));
    r.run(2.8, Rig::fight(), |_, _| {});
    assert!(!r.holds() && r.uses.is_empty(), "under 3 s: nothing yet");
    r.run(0.4, Rig::fight(), |_, _| {});
    assert!(
        r.holds(),
        "3 s on one spot, no swing landing, a closed door 2 m off on the target's side: combat holds"
    );
    assert_eq!(
        r.uses.len(),
        1,
        "the door is used on the fight's frames, with Open Doors off and no walk"
    );
    assert_eq!(r.said.len(), 1, "and chat says the door is being opened");
    // The server never answered yet: still held. Then the door swings open.
    r.run(1.0, Rig::fight(), |_, _| {});
    assert!(r.holds(), "combat holds while the server hasn't answered");
    r.scene.open.borrow_mut().insert(DOOR);
    r.run(0.2, Rig::fight(), |_, _| {});
    assert!(!r.holds(), "the door open: the fight goes on");
    assert_eq!(r.nav.door_busy(), None, "the opener is done");
    r.run(10.0, Rig::fight(), |_, _| {});
    assert_eq!(
        r.uses.len(),
        1,
        "the open door is not used again (a use would shut it)"
    );
    assert_eq!(r.said.len(), 1, "nor asked for");
}

#[test]
fn a_fight_that_moves_or_lands_its_swings_or_has_the_door_behind_it_leaves_the_door_alone() {
    let nothing = |r: &Rig, what: &str| {
        assert!(
            !r.held.iter().any(|h| *h) && r.uses.is_empty() && r.said.is_empty(),
            "{what}: the door is left alone"
        );
    };
    // Moving: half a metre east and back each second.
    let mut r = Rig::new((2.0, 0.0));
    r.run(8.0, Rig::fight(), |r, _| {
        let x = if (r.now % 2.0) < 1.0 { 0.0 } else { 0.8 };
        *r.scene.me.borrow_mut() = place(x, 0.0);
    });
    nothing(&r, "moving");
    // Swinging, and the swings landing.
    let mut r = Rig::new((2.0, 0.0));
    let swinging = Watch {
        since_landed: Some(1.0),
        ..Rig::fight()
    };
    r.run(8.0, swinging, |_, _| {});
    nothing(&r, "the swings land");
    // The door behind: the monster east, the door west.
    let mut r = Rig::new((-2.0, 0.0));
    r.run(8.0, Rig::fight(), |_, _| {});
    nothing(&r, "the door behind");
    // Too far for running into.
    let mut r = Rig::new((4.5, 0.0));
    r.run(8.0, Rig::fight(), |_, _| {});
    nothing(&r, "the door 4.5 m off");
    // A door only its lever opens: the route walk's.
    let mut r = Rig::with((2.0, 0.0), true);
    r.run(8.0, Rig::fight(), |_, _| {});
    nothing(&r, "a lever's door");
    // The setting off, the run paused, nothing trying to get anywhere.
    for (what, w) in [
        (
            "the setting off",
            Watch {
                on: false,
                ..Rig::fight()
            },
        ),
        (
            "the run paused",
            Watch {
                running: false,
                ..Rig::fight()
            },
        ),
        (
            "neither a fight nor a walk",
            Watch {
                fighting: false,
                ..Rig::fight()
            },
        ),
    ] {
        let mut r = Rig::new((2.0, 0.0));
        r.run(8.0, w, |_, _| {});
        nothing(&r, what);
    }
    // Watched only now and then (another activity had the turn between): each gap starts over.
    let mut r = Rig::new((2.0, 0.0));
    r.run(8.0, Rig::fight(), |r, w| {
        w.fighting = (r.now % 1.5) < DT;
    });
    nothing(&r, "frames 1.5 s apart");
}

#[test]
fn a_walk_stuck_at_a_closed_door_ahead_opens_it_and_not_one_beside_the_way() {
    let walk = |door: (f64, f64)| {
        let mut r = Rig::new(door);
        r.opens = true;
        assert!(r
            .nav
            .start_walk(
                crate::automation::NATIVE,
                1,
                place(0.0, 20.0),
                1.0,
                Vec::new(),
                0.0
            )
            .is_none());
        r.run(6.0, Watch::default(), |r, w| {
            *w = Watch {
                on: true,
                running: true,
                walking: r.nav.holds_forward(crate::automation::NATIVE),
                ..Watch::default()
            };
        });
        r
    };
    // The body never gets anywhere: something holds it at the door.
    let r = walk((0.0, 2.0));
    assert_eq!(
        r.uses.len(),
        1,
        "3 s holding forward on one spot: the closed door ahead is opened, Open Doors off"
    );
    assert!(r.uses[0] >= 3.0, "not before 3 s ({:.2} s)", r.uses[0]);
    assert_eq!(r.said.len(), 1);
    assert!(
        !r.held.iter().any(|h| *h),
        "combat is not held for a walk's door"
    );
    let r = walk((2.0, 0.0));
    assert!(r.uses.is_empty(), "a door beside the way is left shut");
}

#[test]
fn a_locked_door_lets_the_fight_go_on_and_is_left_for_the_locked_wait() {
    let mut r = Rig::new((2.0, 0.0));
    r.locked = true;
    r.run(3.5, Rig::fight(), |_, _| {});
    assert_eq!(r.uses.len(), 1, "rig: the door was used");
    r.run(0.5, Rig::fight(), |_, _| {});
    assert!(
        matches!(r.nav.door_busy(), Some((DOOR, true))),
        "locked: the opener cools down"
    );
    assert!(!r.holds(), "and the fight goes on at once");
    assert_eq!(
        r.nav.take_door_refusals(),
        vec![DOOR],
        "the dungeon patrol hears the opener gave it up"
    );
    r.run(6.0, Rig::fight(), |_, _| {});
    assert_eq!(
        r.nav.door_busy(),
        None,
        "the cooldown ends on the fight's frames, with no walk"
    );
    r.run(20.0, Rig::fight(), |_, _| {});
    assert_eq!(
        (r.uses.len(), r.said.len()),
        (1, 1),
        "a door the server called locked is not used again for the locked wait"
    );
    r.run(10.0, Rig::fight(), |_, _| {});
    assert_eq!(
        r.said.len(),
        2,
        "after the locked wait (30 s) it is tried again"
    );
}

#[test]
fn a_door_that_never_opens_holds_combat_twelve_seconds_at_most_and_is_asked_again_after_ten() {
    let mut r = Rig::new((2.0, 0.0));
    r.run(3.5, Rig::fight(), |_, _| {});
    assert!(r.holds(), "rig: asked, combat held");
    let first = r.uses[0];
    r.run(40.0, Rig::fight(), |_, _| {});
    let held_for = r.held.iter().filter(|h| **h).count() as f64 * DT;
    assert!(
        held_for <= 2.0 * (HOLD_MAX_SECS + 0.2),
        "combat held 12 s at most each time ({held_for:.1} s in all)"
    );
    // The first hold: no longer than 12 s.
    let start = r.held.iter().position(|h| *h).expect("held");
    let len = r.held[start..].iter().take_while(|h| **h).count() as f64 * DT;
    assert!(
        len <= HOLD_MAX_SECS + 0.1,
        "the first hold lasted {len:.1} s"
    );
    assert!(
        r.said.len() >= 2,
        "still stuck at it: the door is asked for again"
    );
    assert!(
        r.said_at.windows(2).all(|w| w[1] - w[0] >= AGAIN_SECS),
        "no sooner than 10 s after the ask before: {:?}",
        r.said_at
    );
    assert!(r.uses[0] - first < 1e-9);
}

#[test]
fn a_door_beside_the_straight_way_to_the_target_is_left_alone() {
    // The monster 6 m east. A side room's door 2 m east and 2.2 m north: in reach, not behind.
    let mut r = Rig::new((2.0, 2.2));
    r.run(8.0, Rig::fight(), |_, _| {});
    assert!(
        !r.held.iter().any(|h| *h) && r.uses.is_empty() && r.said.is_empty(),
        "a door 2.2 m off the way to the target is not the fight's"
    );
    // A little off the line (the character not square on the doorway): still the door in the way.
    let mut r = Rig::new((2.0, 1.2));
    r.run(3.5, Rig::fight(), |_, _| {});
    assert!(r.holds() && r.uses.len() == 1, "1.2 m off the way: opened");
}

#[test]
fn a_blow_or_a_monster_at_hand_on_this_side_of_the_door_presses_the_fight() {
    let (me, door) = ((0.0, 0.0), (2.0, 0.0));
    assert!(!pressed(me, door, false, &[]), "nothing about");
    assert!(pressed(me, door, true, &[]), "struck at a moment ago");
    assert!(
        !pressed(me, door, false, &[(3.0, 0.0)]),
        "the monster behind the door is what the door is opened for"
    );
    assert!(pressed(me, door, false, &[(-1.0, 1.0)]), "one beside it");
    assert!(
        !pressed(me, door, false, &[(-AT_HAND - 0.5, 0.0)]),
        "one out of reach behind it"
    );
}

#[test]
fn the_hold_let_go_of_ends_at_once_and_the_door_is_still_opened() {
    let mut r = Rig::new((2.0, 0.0));
    r.run(3.5, Rig::fight(), |_, _| {});
    assert!(r.holds() && r.uses.len() == 1, "rig: asked, combat held");
    r.td.let_go(r.now);
    assert!(!r.holds(), "the fight goes on at once");
    assert_eq!(r.td.door(), Some(DOOR), "the opener keeps the door");
    r.scene.open.borrow_mut().insert(DOOR);
    r.run(0.2, Rig::fight(), |_, _| {});
    assert_eq!(r.nav.door_busy(), None, "and is done once it is open");
    assert_eq!(r.td.door(), None);
}

#[test]
fn while_the_run_is_not_going_nothing_is_held_and_the_door_is_let_go_of() {
    // Stopped, paused, RynthSuite off or the player at the controls: `running` reads false.
    let mut r = Rig::new((2.0, 0.0));
    r.run(3.5, Rig::fight(), |_, _| {});
    assert!(r.holds() && r.uses.len() == 1, "rig: asked, combat held");
    let stopped = Watch {
        running: false,
        ..Rig::fight()
    };
    let before = r.held.len();
    r.run(DT, stopped, |_, _| {});
    assert!(!r.holds(), "the hold ends on that frame");
    assert_eq!(r.nav.door_busy(), None, "the opener lets go of the door");
    // The opener would use the door again 6 s after a use with no answer.
    r.run(20.0, stopped, |_, _| {});
    assert_eq!(r.uses.len(), 1, "no use while the run is not going");
    assert!(!r.held.iter().skip(before).any(|h| *h), "and no hold");
    // Not going from the start: nothing at all, a walk's door included.
    let mut r = Rig::new((2.0, 0.0));
    r.run(8.0, stopped, |_, _| {});
    assert!(r.uses.is_empty() && r.said.is_empty() && r.nav.door_busy().is_none());
}

#[test]
fn a_stuck_watch_looks_through_the_doors_a_few_times_a_second() {
    // Stuck with the door too far to be the one: looked for again and again.
    let mut r = Rig::new((4.5, 0.0));
    r.run(3.0, Rig::fight(), |_, _| {});
    let mut looks = std::collections::BTreeSet::new();
    let frames = 40;
    for _ in 0..frames {
        r.run(DT, Rig::fight(), |_, _| {});
        looks.extend(r.td.scanned_at.map(f64::to_bits));
    }
    // One look in four frames at the most.
    const { assert!(SCAN_EVERY >= 4.0 * DT) };
    let most = frames / 4 + 1;
    assert!(
        (2..=most).contains(&looks.len()),
        "{} looks in {frames} frames, {most} at most",
        looks.len()
    );
}
