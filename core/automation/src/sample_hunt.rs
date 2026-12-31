//! A scripted beat for tests and pictures: Auto-Combat and the hunting activities over ground
//! with walls, doors (some opened by a lever, some picked), portals and a dungeon's rooms, the
//! character walking at a set pace, and monsters standing where they were placed. Keep Hunting
//! and deaths come with [`Beat::with_away`]. Only with `test-support`.

use std::sync::Arc;
use std::time::Duration;

use pyreal_plugin_api::combat::{DamageType, Side};
use pyreal_plugin_api::{BotFeature, CombatEvent};

use crate::away::{keep_hunting, AwayHandle, AwaySettings};
use crate::combat::{CombatSettings, Fixture, FixtureKind, Monster};
use crate::command::Command;
use crate::hunt::{hunting, HuntHandle, HuntSettings, Rooms, Walked, WalksWanted};
use crate::inventory::{Inventory, Pack};
use crate::sample::ME;
use crate::sample_combat::{monster, Fight, HERE};
use crate::world::{Journey, Place};
use crate::{ActionId, Body, Clock};

/// Where the character comes back to life.
pub const LIFESTONE: Place = Place {
    cell: 0xA9B4_0001,
    x: 10.0,
    y: 10.0,
    z: 0.0,
};

/// The lockpick the character carries when it is given one.
pub const LOCKPICK: u32 = 0x5000_3001;
/// How near a portal a walk is taken through it, with [`Beat::walk_in`], metres.
pub const WALK_IN: f32 = 2.5;
/// How long a portal walked into holds the character in portal space.
const PORTAL_SPACE: Duration = Duration::from_secs(3);

/// The least time between arriving by one portal and using the next, as Empyrean and ACE count it
/// (`Portal.minTimeSinceLastPortal`), and between two tellings of a refusal for it.
const PORTAL_DELAY: Duration = Duration::from_millis(3500);

/// A wall: two ends across the ground, as places.
pub type Wall = (Place, Place);

/// A door across a doorway.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub id: u32,
    pub name: String,
    /// The doorway's two ends.
    pub across: Wall,
    pub open: bool,
    /// The lever that opens it, and where it stands.
    pub lever: Option<(u32, Place)>,
    /// A lockpick opens it after this many tries; `None`: it can't be picked.
    pub picks: Option<u32>,
    /// Whether the server says it opens only by its lever; `None`: it hasn't said.
    pub lever_only: Option<bool>,
}

/// A portal and where it leads.
#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    pub id: u32,
    pub name: String,
    pub at: Place,
    pub to: Place,
}

/// A walk under way: its action, where to, how near.
#[derive(Debug, Clone, Copy)]
struct Walking {
    id: ActionId,
    to: Place,
    within: f32,
    /// How much longer than the straight way the walk is (round a wall).
    detour: f32,
    /// When it last came nearer, for `stuck`.
    nearer_at: Duration,
    best: f32,
    /// How far it was to begin with.
    length: f32,
}

/// The beat.
#[derive(Debug)]
pub struct Beat {
    pub fight: Fight,
    pub hunt: HuntHandle,
    pub away: Option<AwayHandle>,
    pub walls: Vec<Wall>,
    pub doors: Vec<Door>,
    /// The doors whose lock a key or lockpick opened: shut still, until used.
    pub unlocked: Vec<u32>,
    pub portals: Vec<Portal>,
    /// The carried items that send the character somewhere: name, where, and what refuses each
    /// use first.
    pub gems: Vec<(String, Place, std::collections::VecDeque<String>)>,
    /// The carried items used, in turn, and the stance each was used in.
    pub used_items: Vec<(String, crate::character::Stance)>,
    /// Objects a Use When Passing list may name (a Crystal, a switch): id, name, place.
    pub listed: Vec<(u32, String, Place)>,
    /// The listed objects used, in turn.
    pub used: Vec<u32>,
    /// Places a walk can't get into: each a middle and a radius.
    pub stuck: Vec<(Place, f32)>,
    /// Places a walk can't get into and arrives short of, as the travel arrives at the nearest
    /// place to stand to a goal in water or a rock: each a middle and a radius.
    pub short: Vec<(Place, f32)>,
    /// The ground rises this many metres for each metre north of [`HERE`], and the character
    /// stands on it.
    pub slope: f32,
    /// No walk moves the character at all.
    pub frozen: bool,
    /// A walk a shut door ends leaves the character this far before the door, in the cell the
    /// walk goes to.
    pub stops_before_doors: Option<f32>,
    /// A portal takes whoever walks within [`WALK_IN`] of it, as a server's does.
    pub walk_in: bool,
    /// How long the tunnel plays on once the character is placed, before the server hears it has
    /// arrived and counts [`PORTAL_DELAY`] to the next portal; `None` for no such delay.
    pub tunnel: Option<Duration>,
    /// When the character last arrived, and when a refusal was last told.
    arrived_at: Option<Duration>,
    refused_at: Option<Duration>,
    /// Portals whose use is answered and takes the character nowhere.
    pub dead_portals: Vec<u32>,
    /// Uses of a portal the server refused as too soon, told or not.
    pub too_soon: usize,
    /// The dungeon's rooms the world finds, or why it doesn't.
    pub rooms: Result<Rooms, String>,
    /// How long a search for the rooms takes, and how many the hunt asked for.
    pub rooms_take: Duration,
    pub rooms_asked: usize,
    searching: bool,
    /// Whether the world plans the walks an outdoor hunt asks for, how long that takes, and the
    /// searches asked.
    pub plans_walks: bool,
    pub walks_take: Duration,
    pub walk_searches: Vec<WalksWanted>,
    /// What the world finds of the walk to a monster, in place of what its walls say.
    pub planned: Vec<(u32, Walked)>,
    /// The search being planned, and when it is answered.
    planning: Option<(WalksWanted, Duration)>,
    /// How far the field sees monsters, metres.
    pub sees: f32,
    /// Metres a second.
    pub pace: f32,
    /// Every monster of the beat, where it stands, alive or dead.
    pub monsters: Vec<Monster>,
    /// Dead monsters come back where they stood after this long.
    pub respawn: Option<Duration>,
    deaths_at: Vec<(Monster, Duration)>,
    walking: Option<Walking>,
    /// The places a walk through several goes on to after the one walked to.
    through: std::collections::VecDeque<Place>,
    /// Uses that finish later: the action, when, and what they do.
    later: Vec<(ActionId, Duration, Later)>,
    /// Where the character stood each second.
    pub trail: Vec<Place>,
    trail_at: Duration,
    /// Since when the character has lain dead.
    pub dead_since: Option<Duration>,
    /// Experience a kill gives.
    pub per_kill: u64,
    /// Doors a pick was tried on, how many times.
    pub picked: Vec<(u32, u32)>,
    /// The keys the character carries, each with its name and the door it opens.
    pub keys: Vec<(u32, String, u32)>,
    /// Recall spells the character casts, and where each lands it.
    pub recalls: Vec<(u32, Place)>,
    /// The people and vendors a route uses by name, and where each stands.
    pub people: Vec<(u32, String, Place)>,
    /// The chat lines automation said.
    pub said: Vec<String>,
    /// The route lines carried out as commands (a bot's, an extension's or the game's).
    pub commanded: Vec<String>,
    /// Pools of lava, each a middle and a radius: standing in one hurts every second.
    pub lava: Vec<(Place, f32)>,
    /// How often lava hurts, seconds: over 1, on a beat of its own whenever it was stepped in.
    pub lava_every: u64,
    burnt_at: Duration,
    /// Trap plates, each a middle and a reach: one goes off on a body within its reach, at most
    /// once in two seconds, and the host tells it as a hurt of nothing.
    pub plates: Vec<(Place, f32)>,
    plate_at: Option<Duration>,
}

/// What a use does once it finishes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Later {
    Open(u32),
    Teleport(Place),
    Arrive,
    Rooms(u16),
    Journey(Place),
}

/// Whether the segments `a`-`b` and `c`-`d` cross on the ground.
fn cross(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> bool {
    let side = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn flat(p: &Place) -> (f32, f32) {
    let (x, y, _) = p.global();
    (x, y)
}

impl Beat {
    /// Auto-Combat and the hunt over `monsters`, standing at [`HERE`], nothing in the way.
    #[must_use]
    pub fn new(monsters: Vec<Monster>) -> Self {
        Self::with(
            crate::sample_combat::settings(),
            HuntSettings::default(),
            monsters,
        )
    }

    /// The beat with these settings.
    #[must_use]
    pub fn with(combat: CombatSettings, settings: HuntSettings, monsters: Vec<Monster>) -> Self {
        let mut fight = Fight::new(combat, Vec::new());
        let (acts, hunt) = hunting::<Command>(settings, Some(fight.handle.clone()));
        for a in acts {
            fight.engine.add(a);
        }
        for m in &monsters {
            fight.tough(m.id, 100);
        }
        let mut b = Self {
            fight,
            hunt,
            away: None,
            walls: Vec::new(),
            doors: Vec::new(),
            unlocked: Vec::new(),
            portals: Vec::new(),
            gems: Vec::new(),
            used_items: Vec::new(),
            listed: Vec::new(),
            used: Vec::new(),
            stuck: Vec::new(),
            short: Vec::new(),
            slope: 0.0,
            stops_before_doors: None,
            frozen: false,
            walk_in: false,
            tunnel: None,
            arrived_at: None,
            refused_at: None,
            dead_portals: Vec::new(),
            too_soon: 0,
            rooms: Err("no_place".into()),
            rooms_take: Duration::from_secs(1),
            rooms_asked: 0,
            searching: false,
            plans_walks: true,
            walks_take: Duration::from_millis(200),
            walk_searches: Vec::new(),
            planned: Vec::new(),
            planning: None,
            sees: 60.0,
            pace: 4.0,
            monsters,
            respawn: None,
            deaths_at: Vec::new(),
            walking: None,
            through: std::collections::VecDeque::new(),
            later: Vec::new(),
            trail: Vec::new(),
            trail_at: Duration::ZERO,
            dead_since: None,
            per_kill: 1_000,
            picked: Vec::new(),
            keys: Vec::new(),
            recalls: Vec::new(),
            people: Vec::new(),
            commanded: Vec::new(),
            said: Vec::new(),
            lava: Vec::new(),
            lava_every: 1,
            burnt_at: Duration::ZERO,
            plates: Vec::new(),
            plate_at: None,
        };
        b.set();
        b
    }

    /// Keep Hunting While I Am Away too, with `away`, its way back set to where the hunt left off.
    #[must_use]
    pub fn with_away(mut self, away: AwaySettings) -> Self {
        let (acts, handle) = keep_hunting::<Command>(away);
        for a in acts {
            self.fight.engine.add(a);
        }
        handle.set_resume(self.hunt.resume());
        self.away = Some(handle);
        self
    }

    /// A monster `id` named `name` standing at `at`.
    #[must_use]
    pub fn at(id: u32, name: &str, at: Place) -> Monster {
        Monster {
            place: Some(at),
            ..monster(id, name, 0.0)
        }
    }

    /// The place `east` and `north` metres from [`HERE`].
    #[must_use]
    pub fn off(east: f32, north: f32) -> Place {
        HERE.offset(east, north)
    }

    /// Give the character a lockpick and the skill to use it.
    pub fn give_lockpick(&mut self) {
        let c = &mut self.fight.character;
        c.skills.insert(
            crate::hunt::LOCKPICK_SKILL,
            crate::character::Skill {
                name: "Lockpick".into(),
                current: 200,
                trained: true,
            },
        );
    }

    /// Turn `f` on or off.
    ///
    /// # Errors
    /// The world does not allow it.
    pub fn switch(&mut self, f: BotFeature, on: bool) -> Result<(), String> {
        self.set();
        self.fight.engine.set_feature(&mut self.fight.world, f, on)
    }

    #[must_use]
    pub fn here(&self) -> Place {
        self.fight.world.obs.position.unwrap_or(HERE)
    }

    /// Put the character at `p`.
    pub fn stand(&mut self, p: Place) {
        self.fight.world.obs.position = Some(p);
        self.set();
    }

    /// Whether the straight line between two places is clear of walls and shut doors.
    #[must_use]
    pub fn sight(&self, a: &Place, b: &Place) -> bool {
        let (a, b) = (flat(a), flat(b));
        !self
            .walls
            .iter()
            .chain(self.doors.iter().filter(|d| !d.open).map(|d| &d.across))
            .any(|(c, d)| cross(a, b, flat(c), flat(d)))
    }

    /// The shut door across the straight line between two places.
    /// The character comes up to the shut door between `a` and `b`, where the bench has it so.
    fn up_to_door(&mut self, a: &Place, b: &Place) {
        let (Some(short), Some(d)) = (self.stops_before_doors, self.door_between(a, b)) else {
            return;
        };
        let (p, q) = self.doors[d].across;
        let (x, y) = (f32::midpoint(p.x, q.x), f32::midpoint(p.y, q.y));
        let len = ((x - a.x).powi(2) + (y - a.y).powi(2)).sqrt().max(1e-3);
        let t = ((len - short) / len).max(0.0);
        self.fight.world.obs.position = Some(Place {
            cell: b.cell,
            x: a.x + (x - a.x) * t,
            y: a.y + (y - a.y) * t,
            z: a.z,
        });
    }

    fn door_between(&self, a: &Place, b: &Place) -> Option<usize> {
        let (a, b) = (flat(a), flat(b));
        self.doors
            .iter()
            .position(|d| !d.open && cross(a, b, flat(&d.across.0), flat(&d.across.1)))
    }

    /// The walk from `a` to `b` round the walls: the straight line where it is clear, else the
    /// shortest way by the walls' ends; `None` where no way leads there.
    #[must_use]
    pub fn walk_length(&self, a: &Place, b: &Place) -> Option<f32> {
        if self.sight(a, b) {
            return Some(a.across(b));
        }
        // Each wall's two ends, a little past it.
        let mut nodes = vec![*a, *b];
        for (p, q) in &self.walls {
            let (dx, dy) = (flat(q).0 - flat(p).0, flat(q).1 - flat(p).1);
            let len = (dx * dx + dy * dy).sqrt().max(1e-3);
            nodes.push(p.offset(-dx / len, -dy / len));
            nodes.push(q.offset(dx / len, dy / len));
        }
        let mut best = vec![f32::INFINITY; nodes.len()];
        let mut done = vec![false; nodes.len()];
        best[0] = 0.0;
        while let Some(i) = (0..nodes.len())
            .filter(|&i| !done[i] && best[i].is_finite())
            .min_by(|&i, &j| best[i].total_cmp(&best[j]))
        {
            if i == 1 {
                return Some(best[1]);
            }
            done[i] = true;
            for j in 0..nodes.len() {
                if !done[j] && self.sight(&nodes[i], &nodes[j]) {
                    best[j] = best[j].min(best[i] + nodes[i].across(&nodes[j]));
                }
            }
        }
        None
    }

    /// The walk planning of the beat, run in the background as the client's is.
    fn plan_walks(&mut self, now: Duration) {
        if let Some((w, at)) = self.planning.take() {
            if now < at {
                self.planning = Some((w, at));
                return;
            }
            for (id, to) in &w.to {
                let walked = self
                    .planned
                    .iter()
                    .find(|(m, _)| m == id)
                    .map(|(_, found)| *found)
                    .unwrap_or_else(|| {
                        // Only whether the straight walk is clear, when that is all that is asked.
                        let length = if w.straight {
                            self.sight(&w.from, to).then(|| w.from.across(to))
                        } else {
                            self.walk_length(&w.from, to)
                        };
                        match length {
                            Some(length) => Walked::Way { length, end: *to },
                            None => Walked::NoWay,
                        }
                    });
                self.hunt.walk_found(w.search, *id, walked);
            }
            return;
        }
        if !self.plans_walks {
            return;
        }
        let asked = self.walk_searches.last().map(|w| w.search);
        if let Some(w) = self.hunt.walks_wanted().filter(|w| Some(w.search) != asked) {
            self.walk_searches.push(w.clone());
            self.planning = Some((w, now + self.walks_take));
        }
    }

    /// The field: the living monsters within 60 metres with their distance and line of sight,
    /// and the doors, levers and portals within 30.
    pub fn set(&mut self) {
        let here = self.here();
        let mut field = Vec::new();
        for m in &self.monsters {
            if self.fight.hp(m.id) <= 0 {
                continue;
            }
            let Some(p) = m.place else { continue };
            let d = p.distance(&here);
            if d > self.sees {
                continue;
            }
            let mut m = m.clone();
            m.distance = d;
            m.in_sight = Some(self.sight(&here, &p));
            field.push(m);
        }
        field.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        self.fight.field.monsters = field;
        let mut fixtures = Vec::new();
        for d in &self.doors {
            let (a, b) = (d.across.0, d.across.1);
            let mid = Place {
                x: (a.x + b.x) / 2.0,
                y: (a.y + b.y) / 2.0,
                ..a
            };
            fixtures.push(Fixture {
                id: d.id,
                name: d.name.clone(),
                kind: FixtureKind::Door { open: d.open },
                place: mid,
                distance: mid.distance(&here),
                lever_only: d.lever_only,
            });
            if let Some((id, at)) = d.lever {
                fixtures.push(Fixture {
                    id,
                    name: "Lever".into(),
                    kind: FixtureKind::Lever,
                    place: at,
                    distance: at.distance(&here),
                    lever_only: None,
                });
            }
        }
        for p in &self.portals {
            fixtures.push(Fixture {
                id: p.id,
                name: p.name.clone(),
                kind: FixtureKind::Portal,
                place: p.at,
                distance: p.at.distance(&here),
                lever_only: None,
            });
        }
        fixtures.retain(|f| f.distance <= 30.0);
        fixtures.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        self.fight.field.fixtures = fixtures;
        self.fight.field.portals = self.portals.iter().map(|p| p.at).collect();
        let listed = self
            .listed
            .iter()
            .filter(|(_, _, at)| at.distance(&here) <= 30.0)
            .map(|(id, name, at)| crate::combat::Listed {
                id: *id,
                name: name.clone(),
                place: *at,
                in_sight: at.indoors().then(|| self.sight(&here, at)),
            })
            .collect();
        self.fight.field.listed = listed;
        let lockpick = self
            .fight
            .character
            .skill(crate::hunt::LOCKPICK_SKILL)
            .trained;
        let mut inv = Inventory {
            packs: vec![Pack {
                id: ME,
                slots: 102,
                used: 20,
            }],
            ready: true,
            ..Inventory::default()
        };
        if lockpick {
            inv.items.insert(
                LOCKPICK,
                crate::sample_loot::thing(LOCKPICK, "Reliable Lockpick", ME),
            );
        }
        for (id, name, _) in &self.keys {
            inv.items
                .insert(*id, crate::sample_loot::thing(*id, name, ME));
        }
        self.fight.world.obs.inventory = Some(Arc::new(inv));
        self.fight.set();
    }

    /// The character dies where it stands and comes back to life at the lifestone a few seconds
    /// later.
    pub fn die(&mut self, by: &str) {
        let now = self.fight.clock.now();
        self.fight.world.obs.combat.push(CombatEvent::Damage {
            side: Side::Taken,
            other: None,
            name: by.into(),
            amount: 300,
            damage_type: DamageType::Slash,
            critical: false,
            share: None,
            location: None,
            spell: None,
        });
        self.fight.character.health.0 = 0;
        self.fight.world.obs.deaths += 1;
        self.dead_since = Some(now);
        if let Some(w) = self.walking.take() {
            self.fight.world.answer(w.id, Err("you died".into()));
        }
    }

    /// The character has just come out of a portal, on a server with the delay between two.
    pub fn just_arrived(&mut self) {
        self.tunnel = Some(Duration::from_secs(1));
        self.arrived_at = Some(self.fight.clock.now());
    }

    /// A portal used: it sends the character to `to` a moment later, or is refused as too soon
    /// after the last, which the server tells at most once in [`PORTAL_DELAY`].
    fn enter_portal(&mut self, to: Place, now: Duration) {
        let within =
            |at: Option<Duration>| at.is_some_and(|t| now.saturating_sub(t) < PORTAL_DELAY);
        if self.tunnel.is_some() && (self.fight.world.obs.arriving || within(self.arrived_at)) {
            self.too_soon += 1;
            if !within(self.refused_at) {
                self.refused_at = Some(now);
                self.fight.world.obs.portal_too_soon = true;
            }
            return;
        }
        self.later.push((
            ActionId(0),
            now + Duration::from_secs(2),
            Later::Teleport(to),
        ));
    }

    /// Move the clock on `secs` and tick, moving the character along its walk.
    pub fn after(&mut self, secs: f64) {
        self.fight.clock.advance(Duration::from_secs_f64(secs));
        let now = self.fight.clock.now();
        if self
            .dead_since
            .is_some_and(|t| now.saturating_sub(t) >= Duration::from_secs(8))
        {
            self.dead_since = None;
            let c = &mut self.fight.character;
            c.health.0 = c.health.1;
            self.fight.world.obs.vitae += 5;
            self.fight.world.obs.position = Some(LIFESTONE);
        }
        self.step(secs);
        let here = self.here();
        let in_lava = self.lava.iter().any(|(c, r)| here.across(c) < *r);
        let due = now.saturating_sub(self.burnt_at) >= Duration::from_secs(self.lava_every);
        if due && (in_lava || self.lava_every > 1) {
            self.burnt_at = now;
        }
        if due && in_lava {
            self.fight
                .world
                .obs
                .hazard_hits
                .push(crate::hazard::HazardHit {
                    amount: 12,
                    what: "lava".into(),
                });
        }
        if self.plates.iter().any(|(c, r)| here.across(c) < *r)
            && self
                .plate_at
                .is_none_or(|t| now.saturating_sub(t) >= Duration::from_secs(2))
        {
            self.plate_at = Some(now);
            self.fight
                .world
                .obs
                .hazard_hits
                .push(crate::hazard::HazardHit {
                    amount: 0,
                    what: "Tusker's Friend".into(),
                });
        }
        // A search for the rooms runs in the background, whatever the engine does meanwhile.
        if let Some(d) = self.hunt.rooms_wanted().filter(|_| !self.searching) {
            self.searching = true;
            self.rooms_asked += 1;
            self.later
                .push((ActionId(0), now + self.rooms_take, Later::Rooms(d)));
        }
        self.plan_walks(now);
        let due: Vec<(ActionId, Later)> = self
            .later
            .iter()
            .filter(|(_, t, _)| now >= *t)
            .map(|(id, _, l)| (*id, *l))
            .collect();
        self.later.retain(|(_, t, _)| now < *t);
        for (id, l) in due {
            match l {
                Later::Open(door) => {
                    if let Some(d) = self.doors.iter_mut().find(|d| d.id == door) {
                        d.open = true;
                    }
                }
                Later::Teleport(to) | Later::Journey(to) => {
                    self.fight.world.obs.position = Some(to);
                    self.fight.world.obs.portal_space = false;
                    if let (Some(tunnel), Later::Teleport(_)) = (self.tunnel, l) {
                        self.fight.world.obs.arriving = true;
                        self.later.push((ActionId(0), now + tunnel, Later::Arrive));
                    }
                    if matches!(l, Later::Journey(_)) {
                        self.fight.world.obs.journeys.push(Journey {
                            walked: 50.0,
                            seconds: 20.0,
                            ..Journey::default()
                        });
                    }
                }
                Later::Arrive => {
                    self.fight.world.obs.arriving = false;
                    self.arrived_at = Some(now);
                }
                Later::Rooms(d) => {
                    self.searching = false;
                    match &self.rooms {
                        Ok(r) => self.fight.world.obs.rooms = Some(Arc::new(r.clone())),
                        Err(why) => self.hunt.rooms_not_found(d, why),
                    }
                }
            }
            if id != ActionId(0) {
                self.fight.world.answer(id, Ok(()));
            }
        }
        // The dead come back where they stood, as new monsters.
        if let Some(after) = self.respawn {
            for m in &self.monsters {
                if self.fight.hp(m.id) <= 0 && !self.deaths_at.iter().any(|(d, _)| d.id == m.id) {
                    self.deaths_at.push((m.clone(), now));
                }
            }
            let back: Vec<u32> = self
                .deaths_at
                .iter()
                .filter(|(_, t)| now.saturating_sub(*t) >= after)
                .map(|(m, _)| m.id)
                .collect();
            self.deaths_at
                .retain(|(_, t)| now.saturating_sub(*t) < after);
            for old in back {
                let id = old + 0x0001_0000;
                if let Some(m) = self.monsters.iter_mut().find(|m| m.id == old) {
                    m.id = id;
                }
                self.fight.tough(id, 100);
            }
        }
        if now.saturating_sub(self.trail_at) >= Duration::from_secs(1) || self.trail.is_empty() {
            self.trail_at = now;
            self.trail.push(self.here());
        }
        self.set();
        let kills = self
            .fight
            .world
            .obs
            .combat
            .iter()
            .filter(|e| matches!(e, CombatEvent::Kill { own: true, .. }))
            .count();
        self.fight.world.obs.experience += u64::try_from(kills).unwrap_or(0) * self.per_kill;
        self.fight.engine.tick(&mut self.fight.world);
        self.fight.world.obs.combat.clear();
    }

    /// The walk under way, carried on by `secs`.
    fn step(&mut self, secs: f64) {
        let Some(mut w) = self.walking else { return };
        let now = self.fight.clock.now();
        let here = self.here();
        let left = here.across(&w.to);
        if left <= w.within {
            self.walking = None;
            // On to the next of a walk through several, without a stop.
            if let Some(next) = self.through.pop_front() {
                if self.door_between(&here, &next).is_some() {
                    self.up_to_door(&here, &next);
                    self.through.clear();
                    self.fight.world.answer(w.id, Err("door_shut".into()));
                    return;
                }
                let d = here.across(&next);
                self.walking = Some(Walking {
                    to: next,
                    detour: if self.sight(&here, &next) { 1.0 } else { 1.5 },
                    nearer_at: now,
                    best: d,
                    length: d,
                    ..w
                });
                return;
            }
            self.fight.world.answer(w.id, Ok(()));
            return;
        }
        #[allow(clippy::cast_possible_truncation)]
        let stride = self.pace * secs as f32 / w.detour;
        let t = (stride / left).min(1.0);
        let (hx, hy, hz) = here.global();
        let (tx, ty, tz) = w.to.global();
        let mut next = here.offset((tx - hx) * t, (ty - hy) * t);
        next.z = hz + (tz - hz) * t;
        if here.indoors() {
            // Half way there it is in the room it walks to.
            next.cell = if left - stride < w.length / 2.0 {
                w.to.cell
            } else {
                here.cell
            };
            next.x = here.x + (w.to.x - here.x) * t;
            next.y = here.y + (w.to.y - here.y) * t;
        }
        if self.slope.abs() > f32::EPSILON && !here.indoors() {
            next.z = HERE.z + self.slope * (next.global().1 - HERE.global().1);
        }
        let into = |areas: &[(Place, f32)]| {
            areas
                .iter()
                .any(|(c, r)| next.across(c) < *r && here.across(c) >= *r - 0.01)
        };
        // At the edge of a place no walk gets into: arrived, as near as a body stands.
        if into(&self.short) {
            self.walking = None;
            self.through.clear();
            self.fight.world.answer(w.id, Ok(()));
            return;
        }
        let blocked = self.frozen || into(&self.stuck);
        if !blocked {
            self.fight.world.obs.position = Some(next);
            self.fight.world.obs.signals.push(crate::Signal::Moved);
            let into = self
                .portals
                .iter()
                .find(|p| self.walk_in && next.across(&p.at) <= WALK_IN)
                .map(|p| p.to);
            // Into portal space at once; the walk ends where it lets out.
            if let Some(to) = into {
                self.walking = None;
                self.through.clear();
                self.fight.world.obs.portal_space = true;
                self.later
                    .push((w.id, now + PORTAL_SPACE, Later::Teleport(to)));
                return;
            }
        }
        let d = self.here().across(&w.to);
        if d < w.best - 0.5 {
            w.best = d;
            w.nearer_at = now;
        }
        if now.saturating_sub(w.nearer_at) >= Duration::from_secs(6) {
            self.walking = None;
            self.fight.world.answer(w.id, Err("stuck".into()));
            return;
        }
        self.walking = Some(w);
    }

    /// Tick and answer, `ticks` times a tenth of a second apart.
    pub fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.after(0.1);
            self.serve();
        }
    }

    /// Run for `secs` seconds of the clock.
    pub fn run_for(&mut self, secs: f64) {
        let tenths = (Duration::from_secs_f64(secs).as_millis() + 50) / 100;
        self.run(usize::try_from(tenths).unwrap_or(usize::MAX));
    }

    /// Run until `done` holds or `secs` pass; whether it held.
    pub fn run_until(&mut self, secs: f64, mut done: impl FnMut(&Self) -> bool) -> bool {
        let tenths = (Duration::from_secs_f64(secs).as_millis() + 50) / 100;
        for _ in 0..tenths {
            if done(self) {
                return true;
            }
            self.after(0.1);
            self.serve();
        }
        done(self)
    }

    /// Answer every action out as the world would: walks take their time, doors, levers,
    /// lockpicks and portals do what they do, and the fight answers the rest.
    pub fn serve(&mut self) {
        let now = self.fight.clock.now();
        // Lines said are said.
        for id in self.fight.world.outstanding().to_vec() {
            let line = self
                .fight
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .and_then(|(_, a)| match &a.body {
                    Body::Line(l) => Some(l.clone()),
                    Body::Command(_) => None,
                });
            if let Some(l) = line {
                self.said.push(l);
                self.fight.world.answer(id, Ok(()));
            }
        }
        for id in self.fight.world.outstanding().to_vec() {
            let Some(cmd) = self
                .fight
                .world
                .sent
                .iter()
                .find(|(i, _)| *i == id)
                .and_then(|(_, a)| match &a.body {
                    Body::Command(c) => Some(c.clone()),
                    Body::Line(_) => None,
                })
            else {
                continue;
            };
            // This world walks a route's leg as it walks to any place: the steering is the
            // host's.
            let cmd = match cmd {
                Command::Leg(leg) => Command::Walk {
                    to: leg.to,
                    within: leg.within,
                    drops: true,
                },
                c => c,
            };
            match cmd {
                Command::Walk { to, within, .. } => {
                    self.fight.world.hold(id);
                    if let Some(w) = self.walking.take() {
                        self.fight.world.answer(w.id, Err("replaced".into()));
                    }
                    let here = self.here();
                    if self.door_between(&here, &to).is_some() {
                        self.up_to_door(&here, &to);
                        self.fight.world.answer(id, Err("door_shut".into()));
                        continue;
                    }
                    let detour = if self.sight(&here, &to) { 1.0 } else { 1.5 };
                    self.walking = Some(Walking {
                        id,
                        to,
                        within,
                        detour,
                        nearer_at: now,
                        best: here.across(&to),
                        length: here.across(&to),
                    });
                }
                Command::WalkThrough(points) => {
                    self.fight.world.hold(id);
                    if let Some(w) = self.walking.take() {
                        self.fight.world.answer(w.id, Err("replaced".into()));
                    }
                    let mut points: std::collections::VecDeque<Place> = points.into();
                    let Some(first) = points.pop_front() else {
                        self.fight.world.answer(id, Err("no_target".into()));
                        continue;
                    };
                    let here = self.here();
                    if self.door_between(&here, &first).is_some() {
                        self.up_to_door(&here, &first);
                        self.fight.world.answer(id, Err("door_shut".into()));
                        continue;
                    }
                    let detour = if self.sight(&here, &first) { 1.0 } else { 1.5 };
                    self.through = points;
                    self.walking = Some(Walking {
                        id,
                        to: first,
                        within: 1.0,
                        detour,
                        nearer_at: now,
                        best: here.across(&first),
                        length: here.across(&first),
                    });
                }
                Command::Use(target) => {
                    if let Some(d) = self
                        .doors
                        .iter()
                        .find(|d| d.lever.is_some_and(|(l, _)| l == target))
                    {
                        // The lever answers at once; its door swings open a moment later.
                        self.fight.world.hold(id);
                        let door = d.id;
                        self.fight.world.answer(id, Ok(()));
                        self.later.push((
                            ActionId(0),
                            now + Duration::from_secs(1),
                            Later::Open(door),
                        ));
                    } else if let Some(d) = self.doors.iter_mut().find(|d| d.id == target) {
                        self.fight.world.hold(id);
                        let opens = self.unlocked.contains(&target);
                        d.open ^= opens;
                        let answer = opens.then_some(()).ok_or("The door is locked!".to_owned());
                        self.fight.world.answer(id, answer);
                    } else if self.listed.iter().any(|(l, _, _)| *l == target) {
                        self.fight.world.hold(id);
                        self.used.push(target);
                        self.fight.world.answer(id, Ok(()));
                    } else if let Some(p) = self.portals.iter().find(|p| p.id == target) {
                        self.fight.world.hold(id);
                        let to = p.to;
                        self.fight.world.answer(id, Ok(()));
                        if !self.dead_portals.contains(&target) {
                            self.enter_portal(to, now);
                        }
                    }
                }
                Command::UseOn { item, target } if self.keys.iter().any(|(k, _, _)| *k == item) => {
                    self.fight.world.hold(id);
                    let fits = self.keys.iter().any(|(k, _, d)| *k == item && *d == target);
                    if fits {
                        self.unlocked.push(target);
                        self.fight.world.answer(id, Ok(()));
                    } else {
                        self.fight
                            .world
                            .answer(id, Err("the key does not fit".into()));
                    }
                }
                Command::Cast {
                    spell,
                    target: None,
                } if self.recalls.iter().any(|(s, _)| *s == spell) => {
                    self.fight.world.hold(id);
                    let to = self
                        .recalls
                        .iter()
                        .find(|(s, _)| *s == spell)
                        .map(|(_, p)| *p)
                        .unwrap_or(LIFESTONE);
                    self.fight.world.answer(id, Ok(()));
                    self.later.push((
                        ActionId(0),
                        now + Duration::from_secs(3),
                        Later::Teleport(to),
                    ));
                }
                Command::UseOn { item, target } if item == LOCKPICK => {
                    self.fight.world.hold(id);
                    let tries = match self.picked.iter_mut().find(|(d, _)| *d == target) {
                        Some((_, n)) => {
                            *n += 1;
                            *n
                        }
                        None => {
                            self.picked.push((target, 1));
                            1
                        }
                    };
                    let answer = if self.unlocked.contains(&target) {
                        Err(format!(
                            "failed ({:#06x})",
                            crate::activity::ALREADY_UNLOCKED
                        ))
                    } else {
                        Ok(())
                    };
                    if let Some(d) = self.doors.iter().find(|d| d.id == target) {
                        if d.picks.is_some_and(|n| tries >= n) {
                            self.unlocked.push(target);
                        }
                    }
                    self.fight.world.answer(id, answer);
                }
                // A route's chat line, as typed: a command is carried out, anything else said.
                Command::BotLine(line) => {
                    self.fight.world.hold(id);
                    if line.trim_start().starts_with(['/', '@']) {
                        self.commanded.push(line);
                    } else {
                        self.said.push(line);
                    }
                    self.fight.world.answer(id, Ok(()));
                }
                Command::UseCarried(name) => {
                    self.fight.world.hold(id);
                    self.used_items
                        .push((name.clone(), self.fight.character.stance));
                    let gem = self.gems.iter_mut().find(|(n, ..)| *n == name);
                    let answer = match gem {
                        None => Err(format!("{name} {}", Command::NOT_CARRIED)),
                        Some((_, to, refusals)) => match refusals.pop_front() {
                            Some(why) => Err(why),
                            None => {
                                self.later.push((
                                    ActionId(0),
                                    now + Duration::from_secs(1),
                                    Later::Teleport(*to),
                                ));
                                Ok(())
                            }
                        },
                    };
                    self.fight.world.answer(id, answer);
                }
                // The portal, person or vendor with the name in theirs, at any distance, picked
                // as the client picks (`target_pick`).
                Command::UseNamed { name, spot, .. } => {
                    self.fight.world.hold(id);
                    let here = self.here();
                    let found: Vec<_> = self
                        .portals
                        .iter()
                        .filter_map(|p| {
                            let exact = crate::hunt::target_pick::name_match(&p.name, &name)?;
                            Some(crate::hunt::target_pick::Candidate::new(
                                p.id,
                                exact,
                                f64::from(p.at.distance(&here)),
                                Some(&p.at),
                                spot.as_ref(),
                            ))
                        })
                        .collect();
                    let portal = crate::hunt::target_pick::pick(&found)
                        .and_then(|k| self.portals.iter().find(|p| p.id == found[k].id))
                        .map(|p| p.to);
                    let person = self
                        .people
                        .iter()
                        .any(|(_, n, _)| crate::hunt::name_matches(n, &name));
                    if let Some(to) = portal {
                        self.fight.world.answer(id, Ok(()));
                        self.enter_portal(to, now);
                    } else if person {
                        self.fight.world.answer(id, Ok(()));
                    } else {
                        self.fight
                            .world
                            .answer(id, Err(format!("no {name} in sight")));
                    }
                }
                Command::Stop => {
                    self.fight.world.hold(id);
                    if let Some(w) = self.walking.take() {
                        self.fight.world.answer(w.id, Err("stopped".into()));
                    }
                    self.fight.world.answer(id, Ok(()));
                }
                Command::Journey(to) => {
                    self.fight.world.hold(id);
                    let secs = (self.here().distance(&to) / 8.0).clamp(5.0, 120.0);
                    self.later
                        .push((id, now + Duration::from_secs_f32(secs), Later::Journey(to)));
                }
                _ => {}
            }
        }
        self.fight.serve();
        self.set();
    }

    /// The log's lines, as text.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.fight
            .engine
            .log()
            .lines()
            .map(|l| l.text.clone())
            .collect()
    }

    /// Every command sent, in order.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        self.fight.commands()
    }

    /// The places walked to, in order.
    #[must_use]
    pub fn walks(&self) -> Vec<Place> {
        self.commands()
            .into_iter()
            .flat_map(|c| match c {
                Command::Walk { to, .. } => vec![to],
                Command::Leg(leg) => vec![leg.to],
                Command::WalkThrough(points) => points,
                _ => Vec::new(),
            })
            .collect()
    }
}
