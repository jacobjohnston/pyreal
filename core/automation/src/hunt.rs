//! Hunting a route, an area or a dungeon's rooms: where Auto-Combat goes between fights.
//!
//! Two activities share one state. **Hunting a route** (`combat_route`) follows a route's points
//! in turn: walks to each, waits out a pause, uses a portal; a circular route starts over, a
//! linear one turns back at each end, and one walked once ends. **Hunting an area**
//! (`combat_roam`) roams outdoors to place after place within a radius of a centre, Auto-Combat
//! fighting only what is inside it, and in a dungeon patrols its rooms: the nearest room not yet
//! visited this round, then back to where the patrol began, and out again once the room seen
//! longest ago was last seen the revisit time before.
//!
//! Both come after fighting and looting: a walk stops for Auto-Combat, Auto-Loot or anything
//! before them that wants a turn, and the same point or room is walked to again after. A walk is
//! straight where the line is clear and by the walking route round walls otherwise, which opens
//! the doors on the way; a door that won't open is opened by a lever near it, else picked with a
//! lockpick when the character can, else the point or room is passed over. Test Mode walks the
//! same way while Auto-Combat says what it would fight and fights nothing.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::{AutoDomain, BotFeature};

use crate::action::{Action, ActionKind};
use crate::activity::{
    Activity, After, Answer, Priority, Report, Signal, Step, View, Want, GAVE_WAY,
};
use crate::clock::Budget;
use crate::combat::{CombatHandle, FixtureKind};
use crate::command::Command;
use crate::world::{Observation, Place};

/// How near a room's middle the character still counts as in it, metres.
const NEAR_ROOM: f32 = 25.0;

/// How long after pulling a lever or picking a lock the door is looked at again.
const DOOR_WAIT: Duration = Duration::from_secs(2);

/// The skill picking a lock takes.
pub const LOCKPICK_SKILL: u32 = 23;

/// How a route goes on at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    /// It starts over.
    Circular,
    /// It turns back.
    Linear,
    /// It ends.
    Once,
}

impl RouteKind {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Circular => "circular",
            Self::Linear => "back and forth",
            Self::Once => "walked once",
        }
    }
}

/// One point of a route.
#[derive(Debug, Clone, PartialEq)]
pub enum Waypoint {
    /// Walk to it.
    Walk(Place),
    /// Wait there.
    Pause(Duration),
    /// Use the portal of this name standing there, and go through.
    Portal { at: Place, name: String },
    /// A point Hunting a route passes over (a recall, a chat line, a vendor, a jump), named.
    Other { at: Option<Place>, what: String },
}

impl Waypoint {
    /// Where it is, for the points that have a place.
    #[must_use]
    pub const fn place(&self) -> Option<&Place> {
        match self {
            Self::Walk(p) | Self::Portal { at: p, .. } => Some(p),
            Self::Other { at, .. } => at.as_ref(),
            Self::Pause(_) => None,
        }
    }
}

/// A route, as a player's route file gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Its name, the file's without the extension.
    pub name: String,
    pub kind: RouteKind,
    pub points: Vec<Waypoint>,
}

/// One room of a dungeon, as a patrol visits it.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomSpot {
    /// Where to stand in it.
    pub centre: Place,
    /// The interior cells its floor lies in, in id order.
    pub cells: Vec<u32>,
    /// The rooms a body walks into from it.
    pub neighbours: Vec<u32>,
}

/// A dungeon's rooms, as the client found them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rooms {
    /// The dungeon's landblock.
    pub dungeon: u16,
    pub rooms: Vec<RoomSpot>,
    /// The room the patrol started in.
    pub start: u32,
}

impl Rooms {
    /// The room `p` stands in: of those holding its cell, the one with the nearest middle.
    #[must_use]
    pub fn room_at(&self, p: &Place) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for (i, r) in self.rooms.iter().enumerate() {
            if r.cells.binary_search(&p.cell).is_err() {
                continue;
            }
            let d = r.centre.distance(p);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, u32::try_from(i).unwrap_or(u32::MAX)));
            }
        }
        best.map(|(_, i)| i)
    }

    /// Steps through joined rooms from `from` to each room; `u32::MAX` for one none reach.
    #[must_use]
    pub fn hops(&self, from: u32) -> Vec<u32> {
        let mut out = vec![u32::MAX; self.rooms.len()];
        let Some(first) = out.get_mut(from as usize) else {
            return out;
        };
        *first = 0;
        let mut queue = std::collections::VecDeque::from([from]);
        while let Some(i) = queue.pop_front() {
            let next = out[i as usize] + 1;
            for &j in &self.rooms[i as usize].neighbours {
                if out.get(j as usize) == Some(&u32::MAX) {
                    out[j as usize] = next;
                    queue.push_back(j);
                }
            }
        }
        out
    }
}

/// Where Hunting an area hunts outdoors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// The middle; where the character stands when it goes on, when none is set.
    pub centre: Option<Place>,
    /// How far across from the middle, metres.
    pub radius: f32,
}

impl Default for Area {
    fn default() -> Self {
        Self {
            centre: None,
            radius: 60.0,
        }
    }
}

/// How the hunt goes.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntSettings {
    /// A point or a room counts as reached within this far, metres.
    pub arrive: f32,
    /// Failed walks to one point or room before it is passed over.
    pub tries: u32,
    /// How long it stands in a room or at a roaming place, for what is near to show itself.
    pub linger: Duration,
    /// A room is visited again once it was last seen this long ago.
    pub revisit: Duration,
    /// The least distance between two roaming places, metres.
    pub roam_step: f32,
    /// How near a door a lever or a portal near a point is looked for, metres.
    pub reach: f32,
    /// Tries at picking a door's lock.
    pub picks: u32,
}

impl Default for HuntSettings {
    fn default() -> Self {
        Self {
            arrive: 3.0,
            tries: 2,
            linger: Duration::from_secs(3),
            revisit: Duration::from_secs(600),
            roam_step: 15.0,
            reach: 12.0,
            picks: 3,
        }
    }
}

/// Where the hunt goes on from after a death: the last route point reached, the area's middle,
/// or the last room visited.
pub type Resume = Rc<RefCell<Option<Place>>>;

/// A walk that failed at a door: what is being tried to open it.
#[derive(Debug, Clone, PartialEq)]
struct DoorWork {
    door: u32,
    name: String,
    lever: Option<u32>,
    picks: u32,
}

/// What was sent last, for its answer.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Walk,
    Portal,
    Rooms,
    Lever,
    Pick,
}

/// A dungeon patrol's progress.
#[derive(Debug, Clone, Default)]
struct Patrol {
    rooms: Option<Arc<Rooms>>,
    /// When each room was last visited.
    visits: Vec<Option<Duration>>,
    /// Rooms passed over this round.
    missed: usize,
    /// The room being walked to, and the room last reached.
    target: Option<u32>,
    at: Option<u32>,
    /// The room the patrol started from, and when the round began.
    home: Option<u32>,
    round_from: Duration,
    rounds: u32,
    /// Walking back to `home` at the end of a round.
    homeward: bool,
    /// When the rooms were last asked for, and why they were not found.
    asked: Option<Duration>,
    missing: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    settings: HuntSettings,
    route: Option<Arc<Route>>,
    area: Area,
    combat: Option<CombatHandle>,
    resume: Resume,
    // A route's progress.
    next: Option<usize>,
    backward: bool,
    finished: bool,
    laps: u32,
    /// A pause or a linger runs until then.
    until: Option<Duration>,
    /// A portal used: waiting to come out somewhere else, from where and until when.
    through: Option<(Place, Duration)>,
    // An area's progress.
    centre: Option<Place>,
    roam: Option<Place>,
    seed: u64,
    patrol: Patrol,
    // Both.
    sent: Option<Sent>,
    fails: u32,
    door: Option<DoorWork>,
    /// A lever pulled or a lock picked: the door is looked at again then.
    door_wait: Option<Duration>,
    /// Doors that would not open this run.
    shut: BTreeSet<u32>,
    route_live: bool,
    area_live: bool,
    doing: Option<String>,
    warning: bool,
    /// Who is speaking: the area's activity, else the route's.
    area_speaks: bool,
    notes: Vec<(bool, String)>,
    shown: Vec<(bool, String)>,
}

type Shared = Rc<RefCell<State>>;

/// The two hunting activities on one shared state, and a handle the client keeps to set the
/// route and the area. `combat` is Auto-Combat's, whose bounds and Test Mode the hunt sets.
#[must_use]
pub fn hunting<C: From<Command> + 'static>(
    settings: HuntSettings,
    combat: Option<CombatHandle>,
) -> (Vec<Box<dyn Activity<C>>>, HuntHandle) {
    let s: Shared = Rc::new(RefCell::new(State {
        settings,
        combat,
        seed: 0x9E37_79B9_7F4A_7C15,
        ..State::default()
    }));
    (
        vec![
            Box::new(RouteHunt { s: Rc::clone(&s) }),
            Box::new(AreaHunt { s: Rc::clone(&s) }),
        ],
        HuntHandle { s },
    )
}

/// The client's hold on the hunt.
#[derive(Debug, Clone)]
pub struct HuntHandle {
    s: Shared,
}

/// How far the hunt has got, for the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// The route point walked to next (from 1), and how many there are.
    pub point: Option<(usize, usize)>,
    /// Rooms visited this round, and how many there are.
    pub rooms: Option<(usize, usize)>,
    /// Rounds of the rooms or laps of the route finished.
    pub rounds: u32,
}

impl HuntHandle {
    #[must_use]
    pub fn settings(&self) -> HuntSettings {
        self.s.borrow().settings.clone()
    }

    pub fn set_settings(&self, settings: HuntSettings) {
        self.s.borrow_mut().settings = settings;
    }

    /// The route Hunting a route follows; a new one starts at its point nearest the character.
    pub fn set_route(&self, route: Option<Arc<Route>>) {
        let mut s = self.s.borrow_mut();
        if s.route != route {
            s.route = route;
            s.next = None;
            s.backward = false;
            s.finished = false;
            s.fails = 0;
            s.door = None;
        }
    }

    #[must_use]
    pub fn route(&self) -> Option<Arc<Route>> {
        self.s.borrow().route.clone()
    }

    /// Where Hunting an area hunts outdoors.
    pub fn set_area(&self, area: Area) {
        let mut s = self.s.borrow_mut();
        if s.area != area {
            s.area = area;
            s.centre = area.centre;
            s.roam = None;
        }
    }

    #[must_use]
    pub fn area(&self) -> Area {
        let s = self.s.borrow();
        Area {
            centre: s.centre.or(s.area.centre),
            radius: s.area.radius,
        }
    }

    /// Test Mode: Auto-Combat says what it would fight and fights nothing while the hunt walks.
    pub fn set_test(&self, test: bool) {
        if let Some(c) = &self.s.borrow().combat {
            c.set_test(test);
        }
    }

    #[must_use]
    pub fn testing(&self) -> bool {
        self.s
            .borrow()
            .combat
            .as_ref()
            .is_some_and(CombatHandle::testing)
    }

    /// Where the hunt goes on from after a death.
    #[must_use]
    pub fn resume(&self) -> Resume {
        Rc::clone(&self.s.borrow().resume)
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        let s = self.s.borrow();
        let point = s
            .route
            .as_ref()
            .and_then(|r| s.next.map(|n| (n + 1, r.points.len())));
        let rooms = s.patrol.rooms.as_ref().map(|r| {
            let seen = s
                .patrol
                .visits
                .iter()
                .filter(|v| v.is_some_and(|t| t >= s.patrol.round_from))
                .count();
            (seen, r.rooms.len())
        });
        Progress {
            point,
            rooms,
            rounds: s.laps + s.patrol.rounds,
        }
    }
}

/// Following a route's points.
#[derive(Debug)]
pub struct RouteHunt {
    s: Shared,
}

/// Roaming an area outdoors, or patrolling a dungeon's rooms.
#[derive(Debug)]
pub struct AreaHunt {
    s: Shared,
}

fn walk<C: From<Command>>(to: Place, within: f32, metres: f32, what: &str) -> Step<C> {
    // A slow walk round walls takes about twice the straight distance at two metres a second.
    let secs = (metres.max(10.0) + 20.0).min(300.0);
    Step::Act(
        Action::command(
            ActionKind::Move,
            Some(AutoDomain::Nav),
            C::from(Command::Walk { to, within }),
            what,
        )
        .with_timeout(Duration::from_secs_f32(secs)),
    )
}

impl State {
    fn say(&mut self, doing: impl Into<String>, warning: bool) {
        self.doing = Some(doing.into());
        self.warning = warning;
    }

    fn note(&mut self, line: impl Into<String>) {
        let line = (self.area_speaks, line.into());
        if !self.notes.contains(&line) {
            self.notes.push(line);
            if self.notes.len() > 20 {
                self.notes.remove(0);
            }
        }
    }

    /// The last few notes of the area's activity, or the route's.
    fn last_notes(&self, area: bool) -> Vec<String> {
        let mine: Vec<String> = self
            .notes
            .iter()
            .filter(|(a, _)| *a == area)
            .map(|(_, n)| n.clone())
            .collect();
        mine[mine.len().saturating_sub(4)..].to_vec()
    }

    /// A walk failed for `why`: a door to open, or one more failure toward passing it over.
    /// Answers whether the point or room is to be passed over.
    fn walk_failed(&mut self, why: &str, w: &Observation) -> bool {
        if why == GAVE_WAY {
            return false;
        }
        if why.contains("door") && self.door.is_none() {
            if let Some(d) = self.shut_door(w) {
                self.door = Some(d);
                return false;
            }
        }
        self.fails += 1;
        self.fails >= self.settings.tries
    }

    /// The nearest shut door near the character not yet given up on.
    fn shut_door(&self, w: &Observation) -> Option<DoorWork> {
        let f = w.field.as_ref()?;
        let door = f.fixtures.iter().find(|x| {
            x.kind == FixtureKind::Door { open: false }
                && x.distance <= self.settings.reach
                && !self.shut.contains(&x.id)
        })?;
        let lever = f
            .fixtures
            .iter()
            .filter(|x| x.kind == FixtureKind::Lever)
            .find(|x| x.place.distance(&door.place) <= self.settings.reach)
            .map(|x| x.id);
        Some(DoorWork {
            door: door.id,
            name: door.name.clone(),
            lever,
            picks: 0,
        })
    }

    /// The next step at a shut door: its lever, then a lockpick; `None` once nothing more can be
    /// tried, the door given up on.
    fn open_door<C: From<Command>>(&mut self, w: &Observation) -> Option<Step<C>> {
        let d = self.door.clone()?;
        let open = w
            .field
            .as_ref()
            .and_then(|f| f.fixtures.iter().find(|x| x.id == d.door))
            .is_none_or(|x| x.kind == FixtureKind::Door { open: true });
        if open {
            self.door = None;
            self.note(format!("The {} is open.", d.name));
            return None;
        }
        if let Some(lever) = d.lever {
            if let Some(dw) = self.door.as_mut() {
                dw.lever = None;
            }
            self.sent = Some(Sent::Lever);
            self.say(format!("Pulling the lever by the {}.", d.name), false);
            return Some(Step::Act(Action::command(
                ActionKind::Use,
                Some(AutoDomain::Nav),
                C::from(Command::Use(lever)),
                format!("pulling the lever by the {}", d.name),
            )));
        }
        let pick = lockpick(w);
        if d.picks < self.settings.picks {
            if let Some(pick) = pick {
                if let Some(dw) = self.door.as_mut() {
                    dw.picks += 1;
                }
                self.sent = Some(Sent::Pick);
                self.say(format!("Picking the lock of the {}.", d.name), false);
                return Some(Step::Act(Action::command(
                    ActionKind::Use,
                    Some(AutoDomain::Nav),
                    C::from(Command::UseOn {
                        item: pick,
                        target: d.door,
                    }),
                    format!("picking the lock of the {}", d.name),
                )));
            }
        }
        let why = if pick.is_some() {
            "its lock did not give"
        } else {
            "there is no lever by it and no lockpick to pick it with"
        };
        self.note(format!("The {} would not open: {why}.", d.name));
        self.shut.insert(d.door);
        self.door = None;
        self.fails = self.settings.tries;
        None
    }

    /// The route point nearest `here` that has a place.
    fn nearest_point(route: &Route, here: Option<&Place>) -> usize {
        let Some(here) = here else { return 0 };
        route
            .points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.place().map(|q| (i, q.distance(here))))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map_or(0, |(i, _)| i)
    }

    /// Go on to the route's next point; `false` at the end of a route walked once.
    fn advance(&mut self) -> bool {
        self.fails = 0;
        self.door = None;
        let Some(route) = self.route.clone() else {
            return false;
        };
        let n = route.points.len();
        let i = self.next.unwrap_or(0);
        let next = match route.kind {
            RouteKind::Circular if i + 1 >= n => {
                self.laps += 1;
                self.note(format!("Finished a lap of {}.", route.name));
                0
            }
            RouteKind::Once if i + 1 >= n => {
                self.finished = true;
                self.note(format!("Came to the end of {}.", route.name));
                return false;
            }
            RouteKind::Linear if n < 2 => 0,
            RouteKind::Linear if !self.backward && i + 1 >= n => {
                self.backward = true;
                self.laps += 1;
                i - 1
            }
            RouteKind::Linear if self.backward && i == 0 => {
                self.backward = false;
                1
            }
            RouteKind::Linear if self.backward => i - 1,
            _ => i + 1,
        };
        self.next = Some(next);
        true
    }

    /// A pseudo-random number from 0 to 1, the same series each run.
    fn roll(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let top = u16::try_from(self.seed >> 48).unwrap_or(0);
        f32::from(top) / 65_535.0
    }

    /// The next roaming place: inside four fifths of the radius, at least a step from `here`.
    fn roam_to(&mut self, centre: Place, here: &Place) -> Place {
        let r = self.area.radius * 0.8;
        let mut best = centre;
        for _ in 0..24 {
            // A point of the square round the middle, kept only inside the circle.
            let (east, north) = (self.roll() * 2.0 - 1.0, self.roll() * 2.0 - 1.0);
            if east * east + north * north > 1.0 {
                continue;
            }
            let p = centre.offset(east * r, north * r);
            best = p;
            if p.across(here) >= self.settings.roam_step.min(r) {
                break;
            }
        }
        best
    }

    fn set_resume(&self, p: Place) {
        *self.resume.borrow_mut() = Some(p);
    }
}

/// A lockpick the character carries, when it can pick locks.
fn lockpick(w: &Observation) -> Option<u32> {
    let c = w.character.as_ref()?;
    if !c.skill(LOCKPICK_SKILL).trained {
        return None;
    }
    let inv = w.inventory.as_ref()?;
    inv.carried()
        .filter(|t| t.name.contains("Lockpick"))
        .map(|t| t.id)
        .next()
}

/// Whether `p` counts as reached from `here`.
fn reached(p: &Place, here: Option<&Place>, within: f32) -> bool {
    here.is_some_and(|h| h.across(p) <= within && (h.z - p.z).abs() <= 3.0)
}

fn spoken(d: Duration) -> String {
    match d.as_secs() / 60 {
        0 => "under a minute".to_owned(),
        1 => "a minute".to_owned(),
        n => format!("{n} minutes"),
    }
}

impl<C: From<Command>> Activity<C> for RouteHunt {
    fn id(&self) -> &str {
        "hunt-route"
    }

    fn name(&self) -> &str {
        "Hunting a route"
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatRoute)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::TargetHealth, Signal::Experience]
    }

    fn gives_way(&self) -> bool {
        true
    }

    fn set_live(&mut self, live: bool) {
        self.s.borrow_mut().route_live = live;
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        let Some(route) = s.route.clone() else {
            s.say("No route is chosen. Choose one under Where to Hunt.", true);
            return None;
        };
        if s.finished || route.points.is_empty() {
            return None;
        }
        let i = match s.next {
            Some(i) => i,
            None => {
                let i = State::nearest_point(&route, view.world.position.as_ref());
                s.next = Some(i);
                s.note(format!(
                    "Following {} from point {} of {}.",
                    route.name,
                    i + 1,
                    route.points.len()
                ));
                i
            }
        };
        Some(Want::because(format!(
            "Point {} of {} on {}.",
            i + 1,
            route.points.len(),
            route.name
        )))
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let now = view.now;
        let w = view.world;
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        if s.door.is_some() {
            if s.door_wait.is_some_and(|t| now < t) {
                return Step::Working;
            }
            s.door_wait = None;
            if let Some(step) = s.open_door(w) {
                return step;
            }
        }
        let Some(route) = s.route.clone() else {
            return Step::Done("no route".into());
        };
        let i = s.next.unwrap_or(0);
        let Some(point) = route.points.get(i).cloned() else {
            s.next = Some(0);
            return Step::Working;
        };
        let n = route.points.len();
        if s.fails >= s.settings.tries {
            s.note(format!(
                "Point {} of {} could not be reached, so the route goes on without it.",
                i + 1,
                n
            ));
            if !s.advance() {
                return Step::Done("came to the route's end".into());
            }
            return Step::Working;
        }
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
            if !s.advance() {
                return Step::Done("came to the route's end".into());
            }
            return Step::Working;
        }
        let here = w.position;
        match point {
            Waypoint::Walk(p) => {
                if reached(&p, here.as_ref(), s.settings.arrive) {
                    s.set_resume(p);
                    if !s.advance() {
                        return Step::Done("came to the route's end".into());
                    }
                    return Step::Working;
                }
                let metres = here.map_or(30.0, |h| h.distance(&p));
                s.sent = Some(Sent::Walk);
                s.say(
                    format!("Walking to point {} of {n} on {}.", i + 1, route.name),
                    false,
                );
                let within = s.settings.arrive;
                walk(
                    p,
                    within,
                    metres,
                    &format!("walking to point {} of {n}", i + 1),
                )
            }
            Waypoint::Pause(d) => {
                s.until = Some(now + d);
                s.say(
                    format!("Waiting {} seconds at point {}.", d.as_secs(), i + 1),
                    false,
                );
                Step::Working
            }
            Waypoint::Portal { at, name } => {
                if let Some((from, until)) = s.through {
                    let moved = here.is_some_and(|h| {
                        h.distance(&from) > 20.0 || h.cell >> 16 != from.cell >> 16
                    });
                    if moved {
                        s.through = None;
                        s.note(format!("Went through {name}."));
                        if !s.advance() {
                            return Step::Done("came to the route's end".into());
                        }
                        return Step::Working;
                    }
                    if now < until {
                        return Step::Working;
                    }
                    s.through = None;
                    s.fails += 1;
                    return Step::Working;
                }
                if !reached(&at, here.as_ref(), s.settings.arrive + 2.0) {
                    let metres = here.map_or(30.0, |h| h.distance(&at));
                    s.sent = Some(Sent::Walk);
                    s.say(format!("Walking to {name}."), false);
                    return walk(at, s.settings.arrive, metres, &format!("walking to {name}"));
                }
                let portal = w.field.as_ref().and_then(|f| {
                    f.fixtures
                        .iter()
                        .filter(|x| x.distance <= s.settings.reach)
                        .find(|x| {
                            x.kind == FixtureKind::Portal && x.name.eq_ignore_ascii_case(&name)
                        })
                        .or_else(|| {
                            f.fixtures.iter().find(|x| {
                                x.distance <= s.settings.reach && x.kind == FixtureKind::Portal
                            })
                        })
                        .map(|x| x.id)
                });
                let Some(id) = portal else {
                    s.note(format!(
                        "No portal named {name} is near point {}, so it was passed over.",
                        i + 1
                    ));
                    if !s.advance() {
                        return Step::Done("came to the route's end".into());
                    }
                    return Step::Working;
                };
                s.sent = Some(Sent::Portal);
                s.say(format!("Using {name}."), false);
                Step::Act(Action::command(
                    ActionKind::Use,
                    Some(AutoDomain::Nav),
                    C::from(Command::Use(id)),
                    format!("using {name}"),
                ))
            }
            Waypoint::Other { what, .. } => {
                s.note(format!(
                    "Point {} is a {what} point, which Hunting a route passes over.",
                    i + 1
                ));
                if !s.advance() {
                    return Step::Done("came to the route's end".into());
                }
                Step::Working
            }
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.area_speaks = false;
        let sent = s.sent.take();
        match (sent, answer) {
            (_, Answer::Refused(why)) => {
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            (Some(Sent::Walk), Answer::Done) => After::More,
            (Some(Sent::Walk), Answer::Failed(why)) => {
                s.walk_failed(why, view.world);
                After::More
            }
            (Some(Sent::Walk), Answer::TimedOut) => {
                s.walk_failed("timeout", view.world);
                After::More
            }
            (Some(Sent::Portal), Answer::Done) => {
                let from = view.world.position.unwrap_or_default();
                s.through = Some((from, view.now + Duration::from_secs(15)));
                After::More
            }
            (Some(Sent::Lever | Sent::Pick), _) => {
                s.door_wait = Some(view.now + DOOR_WAIT);
                After::More
            }
            (_, Answer::Failed(_) | Answer::TimedOut) => {
                s.fails += 1;
                After::More
            }
            _ => After::More,
        }
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
        s.until = None;
        s.through = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        take_notes(&self.s, false)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let settings = s
            .route
            .as_ref()
            .map(|r| format!("{}: {} points, {}.", r.name, r.points.len(), r.kind.word()));
        Report {
            settings,
            doing: s.route_live.then(|| s.doing.clone()).flatten(),
            warning: s.warning,
            notes: s.last_notes(false),
            ..Report::default()
        }
    }
}

fn take_notes(s: &Shared, area: bool) -> Vec<String> {
    let mut s = s.borrow_mut();
    let fresh: Vec<(bool, String)> = s
        .notes
        .iter()
        .filter(|n| n.0 == area && !s.shown.contains(n))
        .cloned()
        .collect();
    s.shown.extend(fresh.iter().cloned());
    if s.shown.len() > 200 {
        s.shown.drain(..100);
    }
    fresh.into_iter().map(|(_, n)| n).collect()
}

impl AreaHunt {
    /// The patrol's next room: the nearest not yet visited this round, by steps through the
    /// rooms then straight distance; `None` once every room has been.
    fn next_room(p: &Patrol, from: u32, here: Option<&Place>) -> Option<u32> {
        let rooms = p.rooms.as_ref()?;
        let hops = rooms.hops(from);
        (0..rooms.rooms.len())
            .filter(|&r| {
                p.visits
                    .get(r)
                    .copied()
                    .flatten()
                    .is_none_or(|t| t < p.round_from)
            })
            .filter(|&r| hops[r] != u32::MAX)
            .min_by(|&a, &b| {
                let d = |r: usize| here.map_or(0.0, |h| rooms.rooms[r].centre.distance(h));
                hops[a]
                    .cmp(&hops[b])
                    .then(d(a).total_cmp(&d(b)))
                    .then(a.cmp(&b))
            })
            .and_then(|r| u32::try_from(r).ok())
    }

    fn patrol<C: From<Command>>(s: &mut State, view: &View<'_>) -> Step<C> {
        let now = view.now;
        let w = view.world;
        let here = w.position;
        let dungeon = here.map_or(0, |h| u16::try_from(h.cell >> 16).unwrap_or(0));
        let fresh = w.rooms.as_ref().filter(|r| r.dungeon == dungeon);
        if s.patrol.rooms.as_ref().is_none_or(|r| r.dungeon != dungeon) {
            match fresh {
                Some(r) => {
                    let r = Arc::clone(r);
                    let home = here.and_then(|h| r.room_at(&h)).unwrap_or(r.start);
                    s.note(format!(
                        "This dungeon has {} rooms to patrol.",
                        r.rooms.len()
                    ));
                    s.patrol = Patrol {
                        visits: vec![None; r.rooms.len()],
                        rooms: Some(r),
                        home: Some(home),
                        at: Some(home),
                        round_from: now,
                        ..Patrol::default()
                    };
                    if let Some(v) = s.patrol.visits.get_mut(home as usize) {
                        *v = Some(now);
                    }
                }
                None => {
                    if s.patrol
                        .asked
                        .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(60))
                    {
                        return Step::Working;
                    }
                    s.patrol.asked = Some(now);
                    s.sent = Some(Sent::Rooms);
                    s.say("Finding this dungeon's rooms.", false);
                    return Step::Act(
                        Action::command(
                            ActionKind::Move,
                            None,
                            C::from(Command::FindRooms),
                            "finding this dungeon's rooms",
                        )
                        .with_timeout(Duration::from_secs(120)),
                    );
                }
            }
        }
        let Some(rooms) = s.patrol.rooms.clone() else {
            return Step::Working;
        };
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
        }
        let home = s.patrol.home.unwrap_or(rooms.start);
        // The room last reached, while the character is still near it; else the room it is in.
        let at = s
            .patrol
            .at
            .filter(|&a| {
                rooms
                    .rooms
                    .get(a as usize)
                    .zip(here.as_ref())
                    .is_some_and(|(r, h)| r.centre.distance(h) < NEAR_ROOM)
            })
            .or_else(|| here.and_then(|h| rooms.room_at(&h)))
            .unwrap_or(home);
        // A room given up on is passed over this round.
        if s.fails >= s.settings.tries {
            if let Some(t) = s.patrol.target.take() {
                s.note(format!(
                    "Room {} could not be reached, so the patrol goes on without it.",
                    t + 1
                ));
                if let Some(v) = s.patrol.visits.get_mut(t as usize) {
                    *v = Some(now);
                }
                s.patrol.missed += 1;
            }
            s.fails = 0;
            s.door = None;
        }
        let target = match s.patrol.target {
            Some(t) => t,
            None => match Self::next_room(&s.patrol, at, here.as_ref()) {
                Some(t) => {
                    s.patrol.target = Some(t);
                    t
                }
                None if !s.patrol.homeward && at != home => {
                    s.patrol.homeward = true;
                    s.patrol.target = Some(home);
                    home
                }
                None => {
                    let took = now.saturating_sub(s.patrol.round_from);
                    let n = rooms.rooms.len();
                    let missed = std::mem::take(&mut s.patrol.missed);
                    s.patrol.homeward = false;
                    if n > 1 && missed + 1 >= n {
                        // Nothing was reached: no rest, the watchdog sees no progress.
                        s.note("No room could be reached this round, so the patrol tries again.");
                        s.patrol.round_from = now;
                        s.until = Some(now + Duration::from_secs(10));
                        return Step::Working;
                    }
                    s.patrol.rounds += 1;
                    let line = if missed == 0 {
                        format!("Visited all {n} rooms and came back in {}.", spoken(took))
                    } else {
                        format!(
                            "Visited {} of {n} rooms and came back in {}. {missed} could not be reached.",
                            n - missed,
                            spoken(took)
                        )
                    };
                    s.note(line);
                    // The next round begins once the room seen longest ago is due again.
                    let oldest = s
                        .patrol
                        .visits
                        .iter()
                        .flatten()
                        .min()
                        .copied()
                        .unwrap_or(now);
                    s.until = Some(oldest + s.settings.revisit);
                    s.patrol.round_from = oldest + s.settings.revisit;
                    s.say(
                        format!(
                            "Back where the patrol began. Out again in {}.",
                            spoken(s.settings.revisit)
                        ),
                        false,
                    );
                    return Step::Done("a round of the rooms".into());
                }
            },
        };
        let Some(room) = rooms.rooms.get(target as usize) else {
            s.patrol.target = None;
            return Step::Working;
        };
        if reached(&room.centre, here.as_ref(), s.settings.arrive) || (at == target && s.fails > 0)
        {
            if let Some(v) = s.patrol.visits.get_mut(target as usize) {
                *v = Some(now);
            }
            s.set_resume(room.centre);
            s.patrol.target = None;
            s.patrol.at = Some(target);
            s.fails = 0;
            s.until = Some(now + s.settings.linger);
            return Step::Working;
        }
        let metres = here.map_or(30.0, |h| h.distance(&room.centre));
        s.sent = Some(Sent::Walk);
        let words = if s.patrol.homeward {
            "Walking back to where the patrol began.".to_owned()
        } else {
            format!("Walking to room {} of {}.", target + 1, rooms.rooms.len())
        };
        s.say(words, false);
        let within = s.settings.arrive;
        walk(
            room.centre,
            within,
            metres,
            &format!("walking to room {}", target + 1),
        )
    }

    fn roam<C: From<Command>>(s: &mut State, view: &View<'_>) -> Step<C> {
        let now = view.now;
        let here = view.world.position;
        let Some(centre) = s.centre else {
            return Step::Working;
        };
        if let Some(until) = s.until {
            if now < until {
                return Step::Working;
            }
            s.until = None;
        }
        if s.fails >= s.settings.tries {
            s.note("A roaming place could not be reached, so another was chosen.");
            s.roam = None;
            s.fails = 0;
            s.door = None;
        }
        let Some(h) = here else {
            return Step::Working;
        };
        // Outside the area (a fight ran on past its edge), the way back is to the middle.
        let to = match s.roam {
            Some(p) => p,
            None if h.across(&centre) > s.area.radius => centre,
            None => {
                let p = s.roam_to(centre, &h);
                s.roam = Some(p);
                p
            }
        };
        if reached(&to, here.as_ref(), s.settings.arrive + 1.0) {
            s.roam = None;
            s.fails = 0;
            s.until = Some(now + s.settings.linger);
            return Step::Working;
        }
        s.sent = Some(Sent::Walk);
        s.say("Roaming the area.", false);
        let within = s.settings.arrive;
        walk(to, within, h.distance(&to), "roaming the area")
    }
}

impl<C: From<Command>> Activity<C> for AreaHunt {
    fn id(&self) -> &str {
        "hunt-area"
    }

    fn name(&self) -> &str {
        "Hunting an area"
    }

    fn priority(&self) -> Priority {
        Priority::Travel
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::CombatRoam)
    }

    fn signals(&self) -> &[Signal] {
        &[Signal::Moved, Signal::TargetHealth, Signal::Experience]
    }

    fn gives_way(&self) -> bool {
        true
    }

    fn set_live(&mut self, live: bool) {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        s.area_live = live;
        if !live {
            if let Some(c) = &s.combat {
                c.set_bounds(None);
            }
        }
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        if !s.area_live {
            return;
        }
        let here = view.world.position;
        let outdoors = here.is_some_and(|h| !h.indoors());
        if outdoors && s.centre.is_none() {
            s.centre = s.area.centre.or(here);
            if let Some(c) = s.centre {
                s.set_resume(c);
                let line = format!(
                    "Hunting within {} metres of {}.",
                    s.area.radius.round(),
                    crate::away::where_words(Some(&c)).trim_start_matches("around ")
                );
                s.note(line);
            }
        }
        let bounds = s.centre.filter(|_| outdoors).map(|c| (c, s.area.radius));
        if let Some(c) = &s.combat {
            c.set_bounds(bounds);
        }
    }

    fn want(&mut self, view: &View<'_>) -> Option<Want> {
        let now = view.now;
        let s = self.s.borrow();
        let here = view.world.position?;
        if s.until.is_some_and(|u| now < u)
            && here.indoors()
            && s.patrol.target.is_none()
            && s.patrol.rounds > 0
        {
            // Resting where the patrol began until the next round is due.
            return None;
        }
        if here.indoors() {
            Some(Want::because("Patrolling the dungeon's rooms."))
        } else {
            Some(Want::because("Roaming the area."))
        }
    }

    fn next(&mut self, view: &View<'_>, _budget: &mut Budget<'_>) -> Step<C> {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        if s.door.is_some() {
            if s.door_wait.is_some_and(|t| view.now < t) {
                return Step::Working;
            }
            s.door_wait = None;
            if let Some(step) = s.open_door(view.world) {
                return step;
            }
        }
        let indoors = view.world.position.is_some_and(|h| h.indoors());
        if indoors {
            Self::patrol(&mut s, view)
        } else {
            Self::roam(&mut s, view)
        }
    }

    fn answered(&mut self, answer: &Answer, view: &View<'_>) -> After {
        let mut s = self.s.borrow_mut();
        s.area_speaks = true;
        let sent = s.sent.take();
        match (sent, answer) {
            (_, Answer::Refused(why)) => {
                s.say(format!("Held: {why}"), true);
                After::Failed(why.clone())
            }
            (Some(Sent::Rooms), Answer::Done) => After::More,
            (Some(Sent::Rooms), Answer::Failed(why)) => {
                let line = match why.as_str() {
                    "outdoors" => "This place has no rooms to patrol.".to_owned(),
                    w => format!("The rooms of this dungeon were not found ({w})."),
                };
                s.patrol.missing = Some(line.clone());
                s.note(line.clone());
                s.say(line, true);
                After::More
            }
            (Some(Sent::Rooms), _) => {
                s.note("The rooms of this dungeon took too long to find.");
                After::More
            }
            (Some(Sent::Walk), Answer::Done) => After::More,
            (Some(Sent::Walk), Answer::Failed(why)) => {
                s.walk_failed(why, view.world);
                After::More
            }
            (Some(Sent::Walk), Answer::TimedOut) => {
                s.walk_failed("timeout", view.world);
                After::More
            }
            (Some(Sent::Lever | Sent::Pick), _) => {
                s.door_wait = Some(view.now + DOOR_WAIT);
                After::More
            }
            _ => After::More,
        }
    }

    fn reset(&mut self) {
        let mut s = self.s.borrow_mut();
        s.sent = None;
    }

    fn take_notes(&mut self) -> Vec<String> {
        take_notes(&self.s, true)
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let settings = Some(
            match (s.patrol.rooms.as_ref(), s.centre.or(s.area.centre)) {
                (Some(r), _) => format!(
                    "This dungeon's {} rooms, each visited again after {}.",
                    r.rooms.len(),
                    spoken(s.settings.revisit)
                ),
                (None, Some(c)) => format!(
                    "Within {} metres of {}.",
                    s.area.radius.round(),
                    crate::away::where_words(Some(&c))
                ),
                (None, None) => format!(
                    "Within {} metres of where you stand, or a dungeon's rooms.",
                    s.area.radius.round()
                ),
            },
        );
        Report {
            settings,
            doing: s.area_live.then(|| s.doing.clone()).flatten(),
            warning: s.warning,
            notes: s.last_notes(true),
            ..Report::default()
        }
    }
}
