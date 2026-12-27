//! RynthAi's dungeon hunt in the game, ported from the controller in `RynthAiPlugin.DunHunt.cs`
//! (`HandleDunHuntCommand`, `StartMonsterPatrol`, `TickMonsterPatrolFollow`, `StartDunHunt`,
//! `StopDunHunt`, `TickDunHunt`, `LayDunHuntWalk`, `DunHuntInfoJson`). The hunt walks to the
//! nearest monster combat would fight, else to where the most rooms not seen yet show, and with
//! its rounds (the Dungeon Patrol when Patrol Follows Monsters is on) back to where monsters were
//! found as they come due. What it decides is [`DungeonHunt`]'s, kept here; what reads the map —
//! the shut doors and things in doorways placed, the opening a walk was stuck in, the walking
//! distances and the walk to a goal — is asked of the travel ([`HuntAsk`]) and goes on when it
//! answers. Each walk is a route walked once; the macro on, so fighting, looting and buffing go
//! on as set. Places are metres in the landblock's space.
//!
//! Left out of RynthAi's: the jumps down (`TryDunHuntJump`), the shortcut jumps and stairs as
//! jump links (`DunHuntJumps`, `DunHuntStairs`, `TryLeaveStairs`) and the misses noted for them.
//! The travel's walking distances take the floor map's joins instead where it has them, which
//! walk stairs and ramps as floor.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pyreal_automation::{Place, Route, RouteKind};
use pyreal_navigation::dungeon::explore_run::{took, DoorSight, WOULD_NOT_OPEN};
use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::hunt::{describe, Act, Goal, GoalKind};
use pyreal_navigation::dungeon::patrol::PATROL_OFF_MESSAGE;
use pyreal_navigation::dungeon::{
    nearest_cell, BlockerCandidate, DoorCandidate, DunBuildRefusal, DunExploreRun, DungeonHunt,
    ExploreDoor, Graph, HuntAnswer, HuntAsk, HuntMonster, LaidRoute, PatrolOutcome, RouteAnswer,
    RouteAsk, StuckAsk,
};

use super::dun_explore::{route_of_walk, SeenThing};
use super::dun_patrol::{
    decide_patrol_follow, patrol_replacement_name, Do, DunPatrol, Facts, PatrolFollow,
};

/// What the hunt's walks are called, as the route list shows them.
pub const ROUTE_NAME: &str = "Dungeon hunt";

/// The words the command takes (`DunHuntUsage`).
pub const USAGE: &str = "Usage: /ra dunhunt [start|rounds|stop|status]. It walks to the next monster the client knows of, or to where the most rooms not seen yet show. With rounds it never waits and goes back to where monsters were found as they come due.";

/// How far the monsters it walks to may be, yards (`DunHuntRangeYd`).
pub const RANGE_YD: f64 = 400.0;

/// A monster this far under its room's origin, metres, fell through the floor on the client's own
/// physics: no room's floor lies more than 24 m under it.
const FELL_M: f32 = 30.0;

/// How often it looks for portals, shut doors and things in doorways (`DunHuntCheckMs`).
pub const CHECK_MS: i64 = 1000;

/// How often it decides, unless something asks for it at once (`DunHuntDecideMs`).
pub const DECIDE_MS: i64 = 500;

/// How far ahead on its walk a closed door is opened from, metres (`DunHuntDoorAskM`).
pub const DOOR_AHEAD_M: f64 = 6.0;

/// Where the hunt is, numbered as `radunhunt[]` gives it (`DunHuntState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DunHuntState {
    #[default]
    None = 0,
    Hunting = 1,
    /// The macro or the route walk is off.
    Paused = 2,
    /// Nothing left it can find.
    Waiting = 3,
    Stopped = 4,
}

/// This frame's facts for the hunt beyond the patrol's.
#[derive(Debug, Clone, Default)]
pub struct HuntFacts {
    /// The monsters Auto-Combat would fight within [`RANGE_YD`], each with the priority it
    /// would fight it at (`HuntCandidates`).
    pub monsters: Vec<HuntMonster>,
    /// Of the monsters the hunt keeps ([`DungeonHunt::watched`]), those the client still has or
    /// combat took for dead: not ones to fight any more.
    pub known: BTreeSet<u32>,
    /// Something other than the route walk has the turn: a fight, a loot, buffs (`_activity`).
    pub busy: bool,
    /// The route walked once came to its end (`NavRouteFinished`).
    pub finished: bool,
    /// The doors the route walk gave up on.
    pub given_up_doors: BTreeSet<u32>,
    /// Patrol Follows Monsters is on.
    pub follows_monsters: bool,
    /// Hunting an area is on.
    pub area_hunt: bool,
}

/// How a start was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct How {
    rounds: bool,
    /// The Patrol key (Patrol Follows Monsters): shown and named as the patrol.
    as_patrol: bool,
    /// Followed the character into dungeon `lb` (`TickMonsterPatrolFollow`).
    followed: Option<u32>,
}

/// A command waiting for the next frame, which has the world and the travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Queued {
    /// `/ra dunhunt` or `/ra dunhunt rounds`.
    Start { rounds: bool },
    /// The Patrol key, Patrol On Login or `/ra dunnav-patrol` (`StartMonsterPatrol`).
    Patrol,
}

/// What an ask of the travel was for.
#[derive(Debug)]
enum Kind {
    /// The walking distances, the doors and things placed and the stuck closed, and then the
    /// decision (`TickDunHunt`); a start (`StartDunHunt`) when `start` is set.
    Walks {
        start: Option<(How, Box<DunExploreRun>, usize)>,
        relay: bool,
        decide: bool,
        stuck: bool,
        doors: Vec<DoorCandidate>,
        things: Vec<BlockerCandidate>,
    },
    /// The walk to the goal (`LayDunHuntWalk`).
    Lay { goal: Goal },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    kind: Kind,
}

/// The dungeon hunt's state (RynthAi's `_dunHunt` fields).
#[derive(Debug, Default)]
pub struct DunHunt {
    hunt: DungeonHunt,
    state: DunHuntState,
    as_patrol: bool,
    end_note: String,
    note_logged: String,
    started_at: i64,
    ended_at: i64,
    check_at: i64,
    decide_at: i64,
    walks: i32,
    held_busy: bool,
    /// The shut doors, things in doorways and openings stuck in (`_dunHuntRun`).
    run: Option<DunExploreRun>,
    portal_ids: BTreeSet<u32>,
    /// The route installed for the hunt (`_dunHuntRoute`), and as it was laid, for the stuck.
    route: Option<Arc<Route>>,
    laid: Option<LaidRoute>,
    laid_of: Vec<usize>,
    /// The dungeon's cells with their visible lists, and the landblock they are of.
    graph: Option<Arc<Graph>>,
    graph_lb: u32,
    pending: Option<Pending>,
    queued: Vec<Queued>,
    /// Doors the door opener gave up on, by id, and those already noted.
    refused: BTreeMap<u32, String>,
    refused_seen: BTreeSet<u32>,
    /// The dungeon a patrol making its rounds left, 0 for none, and whether the character
    /// arrived with the run on (`_monsterPatrolFromLb`, `_monsterPatrolArrivedRunning`).
    from_lb: u32,
    arrived_running: bool,
    /// The landblock whose inside cells the travel called a building's: no follow tried there.
    building_lb: u32,
    /// When the character last died, and the deaths seen.
    last_death: Option<i64>,
    deaths_seen: Option<u32>,
    /// A start was carried out at the last answer: the host ends what it takes over from.
    started: bool,
    now_ms: i64,
    running: bool,
    /// The server's owners asked for no dungeon patrol here (`ServerPolicy.PatrolOff`).
    pub patrol_off: bool,
}

/// The place `here` in metres.
fn xyz(p: &Place) -> (f64, f64, f64) {
    (f64::from(p.x), f64::from(p.y), f64::from(p.z))
}

/// A route walked once with no points: the hunt holds the route walk while it decides.
fn empty_route() -> Route {
    Route {
        name: ROUTE_NAME.to_owned(),
        kind: RouteKind::Once,
        points: Vec::new(),
    }
}

/// The seconds of the hunt's clock.
#[allow(clippy::cast_precision_loss)]
fn secs(ms: i64) -> f64 {
    ms as f64 / 1000.0
}

/// The things seen that may stand in a doorway, in its dungeon (`ScanBlockersInto` without the
/// map).
fn scan_blockers(run: &DunExploreRun, lb: u32, seen: &[SeenThing]) -> Vec<BlockerCandidate> {
    seen.iter()
        .filter(|t| run.blocker_candidate(t.id, &t.name, t.class))
        .filter(|t| t.cell != 0 && t.cell >> 16 == lb && t.cell & 0xFFFF >= 0x0100)
        .map(|t| BlockerCandidate {
            id: t.id,
            name: t.name.clone(),
            class: t.class_name.clone(),
            cell: t.cell,
            x: t.x,
            y: t.y,
            z: t.z,
        })
        .collect()
}

impl DunHunt {
    /// The hunt's decisions.
    #[must_use]
    pub const fn hunt(&self) -> &DungeonHunt {
        &self.hunt
    }

    /// The hunt's decisions, to change its settings.
    pub fn hunt_mut(&mut self) -> &mut DungeonHunt {
        &mut self.hunt
    }

    /// Where it is (`_dunHuntState`).
    #[must_use]
    pub const fn state(&self) -> DunHuntState {
        self.state
    }

    /// Hunting, paused or waiting (`DunHuntActive`).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.hunt.active()
    }

    /// The Dungeon Patrol following the monsters (`MonsterPatrolActive`).
    #[must_use]
    pub const fn is_patrol(&self) -> bool {
        self.hunt.active() && self.as_patrol
    }

    /// Whether a monster at `p` fell out of its room: nothing there to walk to.
    fn fell_out(&self, p: &Place) -> bool {
        self.graph
            .as_ref()
            .and_then(|g| g.get(&p.cell))
            .is_some_and(|n| p.z < n.z - FELL_M)
    }

    /// Being started, or on.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.is_active() || self.is_starting()
    }

    /// A start waiting for its frame or being laid: the Patrol key stays shown while it is.
    #[must_use]
    pub fn is_starting(&self) -> bool {
        !self.queued.is_empty()
            || matches!(
                &self.pending,
                Some(Pending {
                    kind: Kind::Walks { start: Some(_), .. },
                    ..
                })
            )
    }

    /// The patrol left its dungeon and waits for the next one, its key still shown.
    #[must_use]
    pub const fn follows(&self) -> bool {
        self.from_lb != 0
    }

    /// The route installed for the hunt.
    #[must_use]
    pub const fn route(&self) -> Option<&Arc<Route>> {
        self.route.as_ref()
    }

    /// Whether `route` is the hunt's own walk, for the door opener (`AskForDoorAhead`).
    #[must_use]
    pub fn walks(&self, route: Option<&Arc<Route>>) -> bool {
        self.is_active() && matches!((&self.route, route), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
    }

    /// Whether the travel's answer `id` is the hunt's.
    #[must_use]
    pub fn owns(&self, id: u64) -> bool {
        self.pending.as_ref().is_some_and(|p| p.id == id)
    }

    /// The travel took the ask just made under `id`.
    pub fn asked_as(&mut self, id: u64) {
        if let Some(p) = &mut self.pending {
            p.id = id;
        }
    }

    /// A start was carried out since the last call: the host ends the explore it takes over
    /// from.
    pub fn take_started(&mut self) -> bool {
        std::mem::take(&mut self.started)
    }

    /// The Patrol key, Patrol On Login or `/ra dunnav-patrol` with Patrol Follows Monsters on
    /// (`StartMonsterPatrol`): at the next frame.
    pub fn want_patrol(&mut self) {
        if !self.queued.contains(&Queued::Patrol) {
            self.queued.push(Queued::Patrol);
        }
    }

    /// The Patrol key turned off before the rounds began: the press waiting and the start being
    /// laid are dropped, as the lap's is (`DunPatrol::cancel_start`, Pyreal 0.5.3). Its answer,
    /// when it comes, is no longer the hunt's.
    pub fn cancel_patrol_start(&mut self) {
        self.queued.retain(|q| *q != Queued::Patrol);
        if matches!(
            &self.pending,
            Some(Pending {
                kind: Kind::Walks { start: Some((how, _, _)), .. },
                ..
            }) if how.as_patrol
        ) {
            self.pending = None;
        }
    }

    /// The door opener gave up on door `id`: a shut door to the hunt, looked at on the next
    /// check.
    pub fn note_door_refused(&mut self, id: u32, why: &str) {
        if id == 0 || !self.is_active() {
            return;
        }
        self.refused.insert(id, why.to_owned());
        self.check_at = 0;
    }

    /// `/ra dunhunt` and what follows it (`HandleDunHuntCommand`). A start waits for the next
    /// frame; the rest are answered now.
    pub fn word(&mut self, words: &[String]) -> Vec<Do> {
        let sub = words
            .first()
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let mut out = Vec::new();
        match sub.as_str() {
            "" => {
                if self.is_active() {
                    self.stop("you stopped it", true, true, &mut out);
                } else {
                    self.queued.push(Queued::Start { rounds: false });
                }
            }
            "start" | "on" => {
                if self.is_active() {
                    out.push(Do::Say(format!(
                        "Dungeon hunt: already on. {}",
                        self.status_line()
                    )));
                } else {
                    self.queued.push(Queued::Start { rounds: false });
                }
            }
            "rounds" => {
                // The rounds are the patrol's farming, so off where the patrol is.
                if self.patrol_off {
                    out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
                } else if self.is_active() {
                    if self.hunt.rounds {
                        out.push(Do::Say(format!(
                            "Dungeon hunt: already making its rounds. {}",
                            self.status_line()
                        )));
                    } else {
                        self.hunt.rounds = true;
                        self.decide_at = 0;
                        out.push(Do::Say(
                            "Dungeon hunt: making its rounds from now on (back to where monsters were found as they come due; /ra dunhunt stop ends it).".to_owned(),
                        ));
                    }
                } else {
                    self.queued.push(Queued::Start { rounds: true });
                }
            }
            "stop" | "off" => {
                if self.is_active() {
                    self.stop("you stopped it", true, true, &mut out);
                } else {
                    self.queued.clear();
                    out.push(Do::Say(
                        "Dungeon hunt: nothing to stop (it isn't on).".to_owned(),
                    ));
                }
            }
            "status" => out.push(Do::Say(self.status_line())),
            _ => out.push(Do::Say(USAGE.to_owned())),
        }
        out
    }

    /// The hunt's name in its lines (`DunHuntName`).
    const fn name(&self) -> &'static str {
        if self.as_patrol {
            "Dungeon Patrol"
        } else {
            "Dungeon hunt"
        }
    }

    fn took(&self) -> String {
        took(self.started_at, self.ended_at, self.now_ms)
    }

    /// The openings of the run's shut doors but those that only wouldn't open when tried.
    fn locked_edges(&self, run: &DunExploreRun) -> BTreeSet<u64> {
        run.doors
            .iter()
            .filter(|d| {
                self.refused
                    .get(&d.id)
                    .is_none_or(|why| why != WOULD_NOT_OPEN)
            })
            .flat_map(|d| d.edges.iter().copied())
            .collect()
    }

    fn shut_doors(&self) -> usize {
        self.run.as_ref().map_or(0, |r| r.doors.len())
    }

    /// The status line (`DunHuntStatusLine`).
    #[must_use]
    pub fn status_line(&self) -> String {
        if self.state == DunHuntState::None {
            return "Dungeon hunt: none yet. /ra dunhunt hunts the dungeon you are in.".to_owned();
        }
        let mut seen = format!(
            "{} cell(s) seen, {} walk(s), {}",
            self.hunt.seen_count(),
            self.walks,
            self.took()
        );
        if self.hunt.rounds {
            seen.push_str(&format!(
                ", making its rounds of {} spot(s) monsters were found at",
                self.hunt.haunt_count()
            ));
        }
        let lb = self.hunt.landblock();
        match self.state {
            DunHuntState::Hunting => format!(
                "Dungeon hunt: on in 0x{lb:04X}, going to {}; {seen}.",
                describe(self.hunt.current())
            ),
            DunHuntState::Paused => format!(
                "Dungeon hunt: paused (macro or navigation off); {seen}. Start the macro to carry on."
            ),
            DunHuntState::Waiting => format!(
                "Dungeon hunt: waiting in 0x{lb:04X}: nothing left it can find ({}); {seen}. A monster coming into view starts it again.",
                self.hunt.note()
            ),
            _ => format!("Dungeon hunt: off ({}); {seen}.", self.end_note),
        }
    }

    /// `radunhunt[]`: the hunt as JSON (`DunHuntInfoJson`): state 0 none, 1 hunting, 2 paused,
    /// 3 waiting with nothing left it can find, 4 off.
    #[must_use]
    pub fn info_json(&self) -> String {
        let g = self.hunt.current();
        let text = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned());
        let target = if g.id == 0 {
            String::new()
        } else {
            format!("{:08X}", g.id)
        };
        let cell = if g.cell == 0 {
            String::new()
        } else {
            format!("{:08X}", g.cell)
        };
        let end = if self.ended_at != 0 {
            self.ended_at
        } else {
            self.now_ms
        };
        let note = if self.state == DunHuntState::Stopped {
            self.end_note.as_str()
        } else {
            self.hunt.note()
        };
        format!(
            "{{\"state\":{},\"landblock\":\"{:04X}\",\"goal\":\"{}\",\"target\":\"{target}\",\"cell\":\"{cell}\",\"seen\":{},\"remembered\":{},\"haunts\":{},\"rounds\":{},\"relooks\":{},\"walks\":{},\"shutdoors\":{},\"secs\":{},\"note\":{}}}",
            self.state as i32,
            self.hunt.landblock(),
            g.kind.word(),
            self.hunt.seen_count(),
            self.hunt.remembered_count(),
            self.hunt.haunt_count(),
            self.hunt.rounds,
            self.hunt.relooks(),
            self.walks,
            self.shut_doors(),
            (end - self.started_at).max(0) / 1000,
            text(note)
        )
    }

    // ── The frame ────────────────────────────────────────────────────────────────────────────

    /// One frame: a command waiting first, then the follow into the next dungeon, then the hunt
    /// (`TickMonsterPatrolFollow`, `TickDunHunt`).
    pub fn tick(
        &mut self,
        f: &Facts<'_>,
        x: &HuntFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
    ) -> Vec<Do> {
        let mut out = Vec::new();
        self.now_ms = f.now_ms;
        self.running = f.running;
        if let Some(seen) = self.deaths_seen {
            if f.deaths > seen {
                self.last_death = Some(f.now_ms);
            }
        }
        self.deaths_seen = Some(f.deaths);
        for id in &x.given_up_doors {
            if self.refused_seen.insert(*id) {
                self.note_door_refused(*id, WOULD_NOT_OPEN);
            }
        }
        // What the character sees and the monsters, every frame, even while the travel works.
        if self.is_active() {
            self.see(f, x);
        }
        if self.pending.is_some() {
            return out;
        }
        if !self.queued.is_empty() {
            match self.queued.remove(0) {
                Queued::Start { rounds } => self.start(
                    How {
                        rounds,
                        as_patrol: false,
                        followed: None,
                    },
                    f,
                    patrol,
                    store,
                    &mut out,
                ),
                Queued::Patrol => self.start_patrol(None, f, patrol, store, &mut out),
            }
            return out;
        }
        if !self.is_active() {
            self.tick_follow(f, x, patrol, store, &mut out);
            return out;
        }
        self.tick_hunt(f, x, patrol, store, &mut out);
        out
    }

    /// What the character sees from where it stands, and the monsters combat would fight
    /// (`See`, `Observe`).
    fn see(&mut self, f: &Facts<'_>, x: &HuntFacts) {
        let Some(here) = f.here else {
            return;
        };
        if here.cell >> 16 != self.hunt.landblock() || here.cell & 0xFFFF < 0x0100 {
            return;
        }
        let now = secs(f.now_ms);
        if let Some(graph) = self
            .graph
            .clone()
            .filter(|_| self.graph_lb == self.hunt.landblock())
        {
            let (hx, hy, hz) = xyz(&here);
            let cell = if graph.contains_key(&here.cell) {
                Some(here.cell)
            } else {
                #[allow(clippy::cast_possible_truncation)]
                nearest_cell(&graph, hx, hy, Some(hz as f32))
            };
            if let Some(cell) = cell {
                self.hunt.see(now, &graph, cell, hx, hy, hz);
            }
        }
        self.hunt
            .observe(now, &x.monsters, |id| x.known.contains(&id));
    }

    /// A patrol making its rounds whose character left its dungeon: on again in the dungeon the
    /// character is in next, by the fixed lap's rule (`TickMonsterPatrolFollow`). Forgotten once
    /// something else is the mode.
    fn tick_follow(
        &mut self,
        f: &Facts<'_>,
        x: &HuntFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        if self.from_lb == 0 {
            return;
        }
        // The key off, too: it shows the wait.
        if !f.flag
            || x.area_hunt
            || patrol.is_active()
            || !x.follows_monsters
            || f.hunt_route.as_ref().is_some_and(|r| !r.points.is_empty())
        {
            self.forget_follow(out);
            return;
        }
        if self.patrol_off {
            self.forget_follow(out);
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            return;
        }
        if !f.running {
            self.arrived_running = false;
        }
        let Some(here) = f.here.filter(|h| h.cell != 0) else {
            return;
        };
        if here.cell >> 16 == self.building_lb {
            return;
        }
        let since_death = self.last_death.map(|t| f.now_ms - t);
        // The same dungeon again is one to start in: the hunt ended on the way out. A building's
        // cells on the landscape are told from a dungeon's by the travel, which refuses there.
        let what = decide_patrol_follow(
            u16::MAX,
            here.cell,
            true,
            f.portaling,
            None,
            since_death,
            self.arrived_running,
            f.keep_after_death,
        );
        if what == PatrolFollow::None {
            return;
        }
        let (was, lb) = (self.from_lb, here.cell >> 16);
        if what != PatrolFollow::Follow {
            self.forget_follow(out);
            let how = if what == PatrolFollow::AfterDeath {
                "after a death"
            } else {
                "with the macro off on the way"
            };
            out.push(Do::Log(format!(
                "Dungeon Patrol: in dungeon 0x{lb:04X} {how}; the patrol was for 0x{was:04X} - not following."
            )));
            out.push(Do::Say(format!(
                "Dungeon Patrol: you are in dungeon 0x{lb:04X} ({how}); the patrol was for dungeon 0x{was:04X}. Press Patrol to patrol here."
            )));
            return;
        }
        out.push(Do::Log(format!(
            "Dungeon Patrol: the character went from dungeon 0x{was:04X} into 0x{lb:04X} - patrolling here."
        )));
        out.push(Do::Say(format!(
            "Dungeon Patrol: followed you into dungeon 0x{lb:04X}."
        )));
        self.start_patrol(Some(lb), f, patrol, store, out);
        // Nothing asked of the travel: no start to wait for.
        if self.pending.is_none() {
            self.forget_follow(out);
        }
    }

    /// The Dungeon Patrol following the monsters (`StartMonsterPatrol`): the hunt making its
    /// rounds, shown and named as the patrol. Asked for again while it runs in this dungeon, it
    /// keeps what it has learnt and only sees to it that the macro and the route walk are on.
    fn start_patrol(
        &mut self,
        followed: Option<u32>,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        if self.patrol_off {
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            if f.flag && !self.is_patrol() {
                out.push(Do::Flag(false));
            }
            return;
        }
        let here_lb = f.here.map_or(0, |h| h.cell >> 16);
        if self.is_patrol() && self.hunt.rounds && here_lb == self.hunt.landblock() {
            out.push(Do::TurnOn);
            if !f.flag {
                out.push(Do::Flag(true));
            }
            out.push(Do::Say(format!(
                "Dungeon Patrol: already on its rounds here. {}",
                self.status_line()
            )));
            return;
        }
        self.start(
            How {
                rounds: true,
                as_patrol: true,
                followed,
            },
            f,
            patrol,
            store,
            out,
        );
    }

    /// The hunt asked for (`StartDunHunt`'s first half): the doors and things of this dungeon
    /// looked at, and the travel asked for its map and walks from here.
    fn start(
        &mut self,
        how: How,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        if how.rounds && self.patrol_off {
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            return;
        }
        let name = if how.as_patrol {
            "Dungeon Patrol"
        } else {
            "Dungeon hunt"
        };
        let Some(here) = f.here else {
            out.push(Do::Say(format!(
                "{name}: your character is not in the world."
            )));
            return;
        };
        if here.cell & 0xFFFF < 0x0100 {
            let what = if how.as_patrol {
                "Dungeon Patrol"
            } else {
                "/ra dunhunt"
            };
            out.push(Do::Say(format!(
                "{what} requires you to be inside a dungeon (cell >= 0x0100)."
            )));
            if how.as_patrol && f.flag && !self.is_active() {
                out.push(Do::Flag(false));
            }
            return;
        }
        let lb = here.cell >> 16;
        let mut run = DunExploreRun::new(f.now_ms);
        run.landblock = lb;
        let doors = self.scan_doors(&mut run, lb, &f.world.doors(), out).1;
        let things = scan_blockers(&run, lb, &f.world.seen());
        let mut ask = patrol.base_ask(here, f, store, out);
        ask.follow = how.followed.is_some();
        let portals = ask.portals.len();
        ask.route = Some(RouteAsk::Hunt(HuntAsk {
            want_graph: true,
            closed: BTreeSet::new(),
            doors: (!f.unlock_doors).then(BTreeSet::new),
            door_candidates: doors.clone(),
            blocker_candidates: things.clone(),
            lay: None,
        }));
        self.pending = Some(Pending {
            id: 0,
            kind: Kind::Walks {
                start: Some((how, Box::new(run), portals)),
                relay: false,
                decide: true,
                stuck: false,
                doors,
                things,
            },
        });
        out.push(Do::Ask(Box::new(ask)));
    }

    /// The doors seen in dungeon `lb`: the run's shut doors that show open taken off, and the
    /// doors newly shut to the character, for the travel to place (`ScanShutDoorsInto`).
    fn scan_doors(
        &mut self,
        run: &mut DunExploreRun,
        lb: u32,
        doors: &[pyreal_navigation::dungeon::explore_run::DoorSighting],
        out: &mut Vec<Do>,
    ) -> (Vec<ExploreDoor>, Vec<DoorCandidate>) {
        let mut opened = Vec::new();
        let mut candidates = Vec::new();
        for s in doors {
            let refused = self.refused.get(&s.id).cloned();
            match run.door_sighted(s, lb, refused.as_deref()) {
                DoorSight::Opened(d) => {
                    self.refused.remove(&s.id);
                    out.push(Do::Log(format!(
                        "Dungeon hunt: shut door 0x{:08X} '{}' is open now",
                        d.id, d.name
                    )));
                    opened.push(d);
                }
                DoorSight::Candidate(why) => candidates.push(DoorCandidate {
                    sighting: s.clone(),
                    why,
                }),
                DoorSight::Ignore => {}
            }
        }
        (opened, candidates)
    }

    /// Ends the hunt (`StopDunHunt`): with `say` a line in chat, with `clear` its route taken off
    /// and the route walk turned off while it is still the one walked.
    fn stop(&mut self, why: &str, say: bool, clear: bool, out: &mut Vec<Do>) {
        self.stop_keyed(why, say, clear, false, out);
    }

    /// [`Self::stop`]; with `key` the Patrol key stays shown, for a patrol that waits for the next
    /// dungeon.
    fn stop_keyed(&mut self, why: &str, say: bool, clear: bool, key: bool, out: &mut Vec<Do>) {
        if !self.hunt.active() {
            return;
        }
        self.hunt.stop();
        self.state = DunHuntState::Stopped;
        self.end_note = why.to_owned();
        self.ended_at = self.now_ms;
        if clear {
            if let Some(r) = &self.route {
                out.push(Do::Clear(Arc::clone(r)));
            }
        }
        self.route = None;
        self.laid = None;
        self.pending = None;
        let took = self.took();
        out.push(Do::Log(format!(
            "Dungeon hunt: off ({why}) in 0x{:04X}: {} cells seen, {} walks, {took}",
            self.hunt.landblock(),
            self.hunt.seen_count(),
            self.walks
        )));
        if say {
            out.push(Do::Say(format!(
                "{} off ({why}): {} cell(s) seen, {} walk(s) in {took}.",
                self.name(),
                self.hunt.seen_count(),
                self.walks
            )));
        }
        if self.as_patrol && !key {
            out.push(Do::Flag(false));
        }
        self.as_patrol = false;
    }

    /// Ends the hunt from outside its frame: another mode took over. A patrol waiting for the
    /// next dungeon waits no more.
    pub fn end(&mut self, why: &str, say: bool, clear: bool) -> Vec<Do> {
        let mut out = Vec::new();
        self.queued.clear();
        self.forget_follow(&mut out);
        self.stop(why, say, clear, &mut out);
        out
    }

    /// Automation was stopped: the hunt ends, and a start being laid is dropped with it, so its
    /// answer turns nothing on.
    pub fn halt(&mut self, why: &str) -> Vec<Do> {
        if !self.is_active() {
            self.pending = None;
        }
        self.end(why, true, true)
    }

    /// The follow into the next dungeon forgotten: the Patrol key off, and the route walk held
    /// for it let go of.
    fn forget_follow(&mut self, out: &mut Vec<Do>) {
        if self.from_lb == 0 {
            return;
        }
        self.from_lb = 0;
        if let Some(r) = self.route.take() {
            out.push(Do::Clear(r));
        }
        out.push(Do::Flag(false));
    }

    /// An empty route installed: the hunt holds the route walk while it decides
    /// (`InstallDunHuntRoute`).
    fn hold(&mut self, out: &mut Vec<Do>) {
        let route = Arc::new(empty_route());
        out.push(Do::Install {
            route: Arc::clone(&route),
            start: 0,
        });
        self.route = Some(route);
        self.laid = None;
        self.laid_of.clear();
    }

    /// The running hunt's frame (`TickDunHunt` up to its walking distances).
    #[allow(clippy::too_many_lines)]
    fn tick_hunt(
        &mut self,
        f: &Facts<'_>,
        x: &HuntFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        // The rounds where the patrol is off: the patrol stood down, a hunt with its rounds on
        // goes on without them.
        if self.hunt.rounds && self.patrol_off {
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            if self.as_patrol {
                self.stop("the patrol is off here", false, true, out);
                return;
            }
            self.hunt.rounds = false;
        }
        // Another route took the hunt's place, or the route walk was ended: it ends, and that
        // route stays.
        let ours = matches!((&self.route, &f.hunt_route), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if !ours {
            let note = if f.hunt_route.is_none() {
                "navigation was ended".to_owned()
            } else {
                format!("{} is the route now", patrol_replacement_name(&f.nav_path))
            };
            self.stop(&note, true, false, out);
            return;
        }
        let Some(here) = f.here.filter(|h| h.cell != 0) else {
            return;
        };
        let lb = self.hunt.landblock();
        if here.cell >> 16 != lb || here.cell & 0xFFFF < 0x0100 {
            let patrolling = self.is_patrol() && self.hunt.rounds;
            self.stop_keyed("you left the dungeon", true, !patrolling, patrolling, out);
            // Patrolling is the mode: it carries on in the dungeon the character goes into. Its
            // key stays on and the route walk is held, with nothing to walk.
            if patrolling {
                self.from_lb = lb;
                self.building_lb = 0;
                self.arrived_running = f.running;
                self.hold(out);
                out.push(Do::Say(
                    "Dungeon Patrol: Patrol stays on. It starts again in the next dungeon you enter."
                        .to_owned(),
                ));
            }
            return;
        }
        let now = f.now_ms;
        // A walk that ran out: an empty route at once, and the next one decided now.
        let walking = self.route.as_ref().is_some_and(|r| !r.points.is_empty());
        if x.finished && walking {
            self.hold(out);
            // Never after a stop or a pause: nothing turns itself back on.
            if f.running {
                out.push(Do::Route(true));
            }
            self.decide_at = 0;
        }
        if !(f.running && f.route_on) {
            if matches!(self.state, DunHuntState::Hunting | DunHuntState::Waiting) {
                self.state = DunHuntState::Paused;
            }
            return;
        }
        // The patrol going on shows its key again, as the lap does.
        if self.as_patrol && !f.flag {
            out.push(Do::Flag(true));
        }
        if self.state == DunHuntState::Paused {
            self.state = if self.hunt.done() {
                DunHuntState::Waiting
            } else {
                DunHuntState::Hunting
            };
        }

        let Some(mut run) = self.run.take() else {
            return;
        };
        let mut relay = false;
        let (mut doors, mut things) = (Vec::new(), Vec::new());
        // Portals, shut doors and things in doorways: the walk laid again round them.
        if now >= self.check_at {
            self.check_at = now + CHECK_MS;
            let lb16 = u16::try_from(lb).unwrap_or(0);
            for p in patrol.portals_seen(lb16, f, out) {
                if self.portal_ids.insert(p.id) {
                    out.push(Do::Log(format!(
                        "Dungeon hunt: portal 0x{:08X} '{}' came into view at ({:.1},{:.1},{:.1}) cell {:08X}: walks kept out of it",
                        p.id, p.name, p.x, p.y, p.z, p.cell
                    )));
                    relay = true;
                }
            }
            let (opened, d) = self.scan_doors(&mut run, lb, &f.world.doors(), out);
            relay |= !opened.is_empty();
            doors = d;
            things = scan_blockers(&run, lb, &f.world.seen());
        }
        // Stuck for good where the map says the way is open: that opening (or the spot) is
        // closed, the goal left.
        let mut stuck = None;
        if let (Some((idx, why)), Some(laid)) = (f.given_up.last(), &self.laid) {
            if run.may_close_stuck() && walking {
                stuck = Some(StuckAsk {
                    route: laid.clone(),
                    active_idx: self.laid_of.get(*idx).copied().unwrap_or(*idx),
                    cell: here.cell,
                    at: xyz(&here),
                    count: run.stuck_notes.len(),
                    things: f.world.things(u16::try_from(lb).unwrap_or(0)),
                    note: if why.is_empty() {
                        String::new()
                    } else {
                        format!(" ({why})")
                    },
                });
            }
        }

        // Only when nothing else has the turn (a fight, loot, buffs come first). Free again: the
        // next walk now, not up to DECIDE_MS after the fight.
        let decide = if x.busy {
            self.hunt.busy();
            self.held_busy = true;
            false
        } else {
            if self.held_busy {
                self.held_busy = false;
                self.decide_at = 0;
            }
            true
        };
        let placing = stuck.is_some() || !doors.is_empty() || !things.is_empty();
        if !placing && (!decide || (!relay && now < self.decide_at)) {
            self.run = Some(run);
            self.log_notes(out);
            return;
        }
        if decide {
            self.decide_at = now + DECIDE_MS;
        }
        self.ask_walks(
            &run, here, relay, decide, stuck, doors, things, f, patrol, store, out,
        );
        self.run = Some(run);
    }

    /// Ask the travel for the walking distances from where the character stands, with the doors
    /// and things seen placed and the stuck closed.
    #[allow(clippy::too_many_arguments)]
    fn ask_walks(
        &mut self,
        run: &DunExploreRun,
        here: Place,
        relay: bool,
        decide: bool,
        stuck: Option<StuckAsk>,
        doors: Vec<DoorCandidate>,
        things: Vec<BlockerCandidate>,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let mut ask = patrol.base_ask(here, f, store, out);
        ask.stuck_edges.clone_from(&run.stuck_edges);
        ask.stuck_spots.clone_from(&run.stuck_spots);
        let is_stuck = stuck.is_some();
        ask.stuck = stuck;
        ask.route = Some(RouteAsk::Hunt(HuntAsk {
            want_graph: self.graph_lb != self.hunt.landblock() || self.graph.is_none(),
            closed: run.door_edges.union(&run.blocked_edges).copied().collect(),
            doors: (!f.unlock_doors).then(|| self.locked_edges(run)),
            door_candidates: doors.clone(),
            blocker_candidates: things.clone(),
            lay: None,
        }));
        self.pending = Some(Pending {
            id: 0,
            kind: Kind::Walks {
                start: None,
                relay,
                decide,
                stuck: is_stuck,
                doors,
                things,
            },
        });
        out.push(Do::Ask(Box::new(ask)));
    }

    /// The hunt's notes for the log, each once (`LogDunHuntNotes`).
    fn log_notes(&mut self, out: &mut Vec<Do>) {
        for note in self.hunt.take_notes() {
            if note == self.note_logged {
                continue;
            }
            out.push(Do::Log(format!("Dungeon hunt: {note}")));
            self.note_logged = note;
        }
    }

    // ── The travel's answers ─────────────────────────────────────────────────────────────────

    /// The travel answered ask `id`.
    pub fn answered(
        &mut self,
        id: u64,
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        x: &HuntFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
    ) -> Vec<Do> {
        let mut out = Vec::new();
        self.now_ms = f.now_ms;
        self.running = f.running;
        if !self.owns(id) {
            return out;
        }
        let Some(p) = self.pending.take() else {
            return out;
        };
        let answer = match outcome.route.as_deref() {
            Some(RouteAnswer::Hunt(a)) => Some(a.as_ref()),
            _ => None,
        };
        match p.kind {
            Kind::Walks {
                start,
                relay,
                decide,
                stuck,
                doors,
                things,
            } => {
                let Some(a) = answer else {
                    self.refused(outcome, start.map(|s| s.0), &mut out);
                    return out;
                };
                let mut relay = relay;
                let fresh = start.is_some();
                if let Some((how, run, portals)) = start {
                    let mut run = *run;
                    place(&mut run, &doors, &things, a, &mut out);
                    self.begin(how, run, portals, a, f, patrol, &mut out);
                } else {
                    if !self.is_active() {
                        return out;
                    }
                    let Some(mut run) = self.run.take() else {
                        return out;
                    };
                    relay |= place(&mut run, &doors, &things, a, &mut out);
                    if stuck {
                        relay |= self.close_stuck(&mut run, outcome, f, &mut out);
                    }
                    self.run = Some(run);
                }
                if let Some(g) = &a.graph {
                    self.graph = Some(Arc::new(g.clone()));
                    self.graph_lb = self.hunt.landblock();
                }
                if decide && self.is_active() {
                    self.decide(a, relay, fresh, f, x, patrol, store, &mut out);
                }
            }
            Kind::Lay { goal } => {
                if !self.is_active() {
                    return out;
                }
                let lay = answer.and_then(|a| a.lay.clone());
                match lay {
                    Some(Ok(w)) if !w.route.points.is_empty() => {
                        let fallback = f.here.map_or(goal.cell, |h| h.cell);
                        let (mut route, _, laid_of) =
                            route_of_walk(&w.route.points, &w.cells, fallback, &[]);
                        route.name = ROUTE_NAME.to_owned();
                        let route = Arc::new(route);
                        out.push(Do::Install {
                            route: Arc::clone(&route),
                            start: 0,
                        });
                        // Never after a stop or a pause: nothing turns itself back on.
                        if f.running {
                            out.push(Do::Route(true));
                        }
                        self.route = Some(route);
                        self.laid = Some(w.route);
                        self.laid_of = laid_of;
                        self.walks += 1;
                        self.state = DunHuntState::Hunting;
                        out.push(Do::Log(format!(
                            "Dungeon hunt: walking to {} ({:.0} m, {} points)",
                            describe(&goal),
                            w.metres,
                            w.cells.len()
                        )));
                    }
                    other => {
                        let why = match other {
                            Some(Err(e)) if !e.is_empty() => e,
                            _ => "no walk laid".to_owned(),
                        };
                        self.hunt.goal_failed(secs(f.now_ms), &why);
                        // The next one at once.
                        self.decide_at = 0;
                    }
                }
                self.log_notes(&mut out);
            }
        }
        out
    }

    /// No walks from here: why, said for a start; out of the dungeon, it ends.
    fn refused(&mut self, outcome: &PatrolOutcome, start: Option<How>, out: &mut Vec<Do>) {
        let (refusal, line) = match &outcome.result {
            Err((r, l)) => (*r, l.clone()),
            Ok(_) => (DunBuildRefusal::Other, String::new()),
        };
        if let Some(how) = start {
            // A follow into a building's cells does nothing there, and waits on.
            if refusal == DunBuildRefusal::Building {
                self.building_lb = how.followed.unwrap_or(0);
                return;
            }
            // A follow that could not start is over.
            if how.followed.is_some() {
                self.forget_follow(out);
            }
            if !line.is_empty() {
                out.push(Do::Say(line));
            }
            if let Some(lb) = how.followed {
                out.push(Do::Say(format!(
                    "Dungeon Patrol: couldn't start in dungeon 0x{lb:04X} from here. Press Patrol to try again."
                )));
            }
            return;
        }
        if refusal == DunBuildRefusal::NotInDungeon {
            self.stop("you left the dungeon", true, true, out);
            return;
        }
        out.push(Do::Log(format!("Dungeon hunt: no walks from here: {line}")));
        // Asked again shortly.
        self.decide_at = self.now_ms + DECIDE_MS;
    }

    /// The start answered (`StartDunHunt`'s second half): the hunt on, holding the route walk,
    /// the macro on, and said.
    #[allow(clippy::too_many_arguments)]
    fn begin(
        &mut self,
        how: How,
        run: DunExploreRun,
        portals: usize,
        a: &HuntAnswer,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        out: &mut Vec<Do>,
    ) {
        let lb = run.landblock;
        if self.is_active() {
            self.stop("started again", false, false, out);
        }
        // The hunt's walks replace the patrol's route.
        patrol.stand_down();
        self.hunt.start(lb, how.rounds);
        self.as_patrol = how.as_patrol;
        // A plain hunt started over a waiting patrol: the wait's key goes off.
        if self.from_lb != 0 && !how.as_patrol {
            out.push(Do::Flag(false));
        }
        self.from_lb = 0;
        let doors = run.doors.len();
        self.run = Some(run);
        self.state = DunHuntState::Hunting;
        self.end_note.clear();
        self.note_logged.clear();
        self.started_at = f.now_ms;
        self.ended_at = 0;
        self.check_at = 0;
        // Decided as soon as the map is in, below.
        self.decide_at = f.now_ms + DECIDE_MS;
        self.walks = 0;
        self.held_busy = false;
        self.portal_ids.clear();
        self.started = true;
        self.hold(out);
        out.push(Do::TurnOn);
        if how.as_patrol {
            out.push(Do::Flag(true));
        }
        let visible = a
            .graph
            .as_ref()
            .is_some_and(|g| g.values().any(|n| n.visible.is_some()));
        out.push(Do::Log(format!(
            "Dungeon hunt: on in 0x{lb:04X} from cell {:08X}: {} cells, {portals} portal(s), {doors} shut door(s), visible-cell lists {}, walking distances over the {}",
            a.start_cell,
            a.graph.as_ref().map_or(0, BTreeMap::len),
            if visible {
                "read"
            } else {
                "not on this map (next-door cells count as seen)"
            },
            if a.on_floor { "floor map" } else { "cells" }
        )));
        let doors_note = if doors > 0 {
            format!(", round {doors} shut door(s)")
        } else {
            String::new()
        };
        out.push(Do::Say(if how.as_patrol {
            format!(
                "Dungeon Patrol on in dungeon 0x{lb:04X}, following the monsters: to the nearest one on foot, a look into the rooms not seen yet, then back to where monsters were found as they come due (rooms without monsters are left alone); kept out of {portals} portal(s){doors_note}. Stop the macro or load a route to end it. The fixed lap through every room instead: Patrol Follows Monsters off."
            )
        } else {
            format!(
                "Dungeon hunt on: to the nearest monster on foot, else to where the most rooms not seen yet show; {}kept out of {portals} portal(s){doors_note}. Fighting, looting and buffing follow your settings. /ra dunhunt stop ends it.",
                if how.rounds {
                    "then back to where monsters were found as they come due (it never waits; places without monsters are left alone); "
                } else {
                    ""
                }
            )
        }));
    }

    /// What the walk was stuck at, closed (`CloseStuckOpening` with the travel's find): true
    /// when something was.
    fn close_stuck(
        &mut self,
        run: &mut DunExploreRun,
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        out: &mut Vec<Do>,
    ) -> bool {
        let Some(s) = &outcome.stuck else {
            return false;
        };
        match &s.spot {
            Some(spot) => run.note_stuck_spot(spot.clone(), &s.note),
            None => {
                for n in run.note_stuck_opening(s.keys.iter().copied(), &s.note, &s.in_doorway) {
                    out.push(Do::Log(format!(
                        "Dungeon hunt: '{n}' stood in the doorway it couldn't get through: each other '{n}' in a doorway is walked round"
                    )));
                }
            }
        }
        out.push(Do::Say(format!(
            "Dungeon hunt: couldn't get past something at {} (not on the dungeon map). Going round it.",
            s.note
        )));
        self.hunt
            .goal_failed(secs(f.now_ms), "couldn't get through");
        true
    }

    /// The decision with the walking distances (`TickDunHunt`'s second half). `fresh`: the
    /// start's answer, decided at once.
    #[allow(clippy::too_many_arguments)]
    fn decide(
        &mut self,
        a: &HuntAnswer,
        relay: bool,
        fresh: bool,
        f: &Facts<'_>,
        x: &HuntFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let Some(here) = f.here.filter(|h| h.cell >> 16 == self.hunt.landblock()) else {
            return;
        };
        let Some(graph) = self.graph.clone() else {
            return;
        };
        // Just started, the macro and the route walk are being turned on.
        if !fresh && !(f.running && f.route_on) {
            return;
        }
        // What it sees now, with the map it may only now have (`See`, `Observe`).
        self.see(f, x);
        let now = secs(f.now_ms);
        let mut d = self.hunt.tick(
            now,
            &graph,
            &a.walk,
            a.start_cell,
            xyz(&here),
            &x.monsters,
            false,
            Some(&a.first_hop),
        );
        if relay && d.act == Act::Keep && self.hunt.current().kind != GoalKind::None {
            d.act = Act::Walk;
            d.goal = self.hunt.current().clone();
            d.replan = true;
        }
        match d.act {
            Act::Keep => {
                // Waiting at a haunt for its monsters to be back: hunting, not "nothing left".
                if self.state == DunHuntState::Waiting && self.hunt.current().kind != GoalKind::None
                {
                    self.state = DunHuntState::Hunting;
                }
            }
            Act::Walk => {
                let mut ask = patrol.base_ask(here, f, store, out);
                if let Some(run) = &self.run {
                    ask.stuck_edges.clone_from(&run.stuck_edges);
                    ask.stuck_spots.clone_from(&run.stuck_spots);
                }
                let closed = self
                    .run
                    .as_ref()
                    .map(|r| r.door_edges.union(&r.blocked_edges).copied().collect())
                    .unwrap_or_default();
                let doors = self.run.as_ref().map(|r| self.locked_edges(r));
                ask.route = Some(RouteAsk::Hunt(HuntAsk {
                    closed,
                    doors: doors.filter(|_| !f.unlock_doors),
                    lay: Some((d.goal.x, d.goal.y, d.goal.z)),
                    ..HuntAsk::default()
                }));
                self.pending = Some(Pending {
                    id: 0,
                    kind: Kind::Lay { goal: d.goal },
                });
                out.push(Do::Ask(Box::new(ask)));
            }
            Act::Idle => {
                if self.route.as_ref().is_some_and(|r| !r.points.is_empty()) {
                    self.hold(out);
                }
                if self.state != DunHuntState::Waiting {
                    self.state = DunHuntState::Waiting;
                    let doors = self.shut_doors();
                    let doors_note = if doors > 0 {
                        format!("; {doors} shut door(s) it can't open")
                    } else {
                        String::new()
                    };
                    let seen = self.hunt.seen_count();
                    out.push(Do::Say(if self.hunt.rounds {
                        format!(
                            "{}: no monster it can walk to found yet ({seen} cell(s) seen{doors_note}). It looks round again as the rooms get {:.0} min old; a monster coming into view starts it at once.",
                            self.name(),
                            self.hunt.relook_after_sec / 60.0
                        )
                    } else {
                        format!(
                            "Dungeon hunt: nothing left it can find here ({seen} cell(s) seen{doors_note}). It waits; a monster coming into view starts it again."
                        )
                    }));
                }
            }
        }
        self.log_notes(out);
    }
}

/// The doors and things the travel placed, taken into the run (`ScanShutDoorsInto`,
/// `ScanBlockersInto`): true when a door was shut or a doorway closed.
fn place(
    run: &mut DunExploreRun,
    doors: &[DoorCandidate],
    things: &[BlockerCandidate],
    a: &HuntAnswer,
    out: &mut Vec<Do>,
) -> bool {
    let mut changed = false;
    for (id, edges) in &a.doors_placed {
        let Some(c) = doors.iter().find(|c| c.sighting.id == *id) else {
            continue;
        };
        let s = &c.sighting;
        if edges.is_empty() {
            run.doors_nowhere.insert(*id);
            out.push(Do::Log(format!(
                "Dungeon hunt: door 0x{id:08X} '{}' ({}) stands in no opening the map knows: left alone",
                s.name, c.why
            )));
            continue;
        }
        let mut door = ExploreDoor::named(s.id, &s.name);
        door.cell = s.cell;
        door.x = s.x;
        door.y = s.y;
        door.z = s.z;
        door.why.clone_from(&c.why);
        door.edges.clone_from(edges);
        run.shut(door);
        changed = true;
        out.push(Do::Log(format!(
            "Dungeon hunt: shut door 0x{id:08X} '{}' ({}) at ({:.1},{:.1},{:.1}) cell {:08X}: {} opening(s) closed for the walks",
            s.name,
            c.why,
            s.x,
            s.y,
            s.z,
            s.cell,
            edges.len()
        )));
    }
    for (id, placed) in &a.blockers_placed {
        let Some(t) = things.iter().find(|t| t.id == *id) else {
            continue;
        };
        match placed {
            None => {
                run.blockers_nowhere.insert(*id);
            }
            Some(dw) => {
                run.blockers.insert(*id, t.name.clone());
                run.blocked_edges.extend(dw.edges.iter().copied());
                changed = true;
                out.push(Do::Log(format!(
                    "Dungeon hunt: 0x{id:08X} '{}' ({}) at ({:.1},{:.1},{:.1}) stands in the doorway between cells {:08X} and {:08X}: closed for the walks",
                    t.name, t.class, t.x, t.y, t.z, dw.cell_a, dw.cell_b
                )));
                out.push(Do::Say(format!(
                    "Dungeon hunt: {} in the doorway between cells {:08X} and {:08X}. Going round it.",
                    t.name, dw.cell_a, dw.cell_b
                )));
            }
        }
    }
    changed
}

// ── The hunt in the client ──────────────────────────────────────────────────────────────────

impl super::Native {
    /// How far monsters are looked for now, in metres: an area hunt and the dungeon hunt walk to
    /// far ones.
    pub(super) fn field_look(&self) -> f32 {
        let roams = self.engine.is_on(pyreal_plugin_api::BotFeature::CombatRoam);
        let look = super::combat::look_for(roams.then_some(self.where_to_hunt.range));
        if self.dun_hunt.is_busy() {
            // LINT-OK: a small constant.
            #[allow(clippy::cast_possible_truncation)]
            return look.max(RANGE_YD as f32);
        }
        look
    }

    /// The hunt's facts beyond the patrol's: the monsters combat would fight, those it keeps that
    /// the client still has, whether something else has the turn, and the route walk's end. The
    /// monsters are gathered only while the hunt is on or being started.
    pub(super) fn hunt_facts(
        &self,
        frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>,
    ) -> HuntFacts {
        // LINT-OK: a small constant.
        #[allow(clippy::cast_possible_truncation)]
        let range = RANGE_YD as f32;
        let busy = self.dun_hunt.is_busy();
        let monsters = self
            .world
            .obs
            .field
            .as_deref()
            .filter(|_| busy)
            .map(|field| {
                field
                    .monsters
                    .iter()
                    .filter(|m| m.health != Some(0.0) && m.distance <= range)
                    .filter_map(|m| {
                        let p = m.place.filter(|p| !self.dun_hunt.fell_out(p))?;
                        let priority = self.combat.hunt_priority(m)?;
                        Some(HuntMonster {
                            id: m.id,
                            name: m.name.clone(),
                            cell: p.cell,
                            x: f64::from(p.x),
                            y: f64::from(p.y),
                            z: f64::from(p.z),
                            priority,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (killed, watched) = if busy {
            (self.combat.killed(), self.dun_hunt.hunt().watched())
        } else {
            (Vec::new(), Vec::new())
        };
        let here = frame.places.player();
        let known = watched
            .into_iter()
            .filter(|id| {
                killed.contains(id)
                    || frame
                        .places
                        .object(pyreal_primitives::ObjectId(*id))
                        .is_some_and(|at| {
                            // Past where monsters are looked for it is only out of sight.
                            here.as_ref().is_none_or(|me| {
                                pyreal_primitives::position::distance(me, &at)
                                    <= self.fighting.reach()
                            })
                        })
            })
            .collect();
        HuntFacts {
            monsters,
            known,
            busy: self.engine.current().is_some_and(|a| a != "hunt-route"),
            finished: self.hunt.route_finished(),
            given_up_doors: self.hunt.doors_given_up(),
            follows_monsters: self.where_to_hunt.follows_monsters,
            area_hunt: self.engine.is_on(pyreal_plugin_api::BotFeature::CombatRoam),
        }
    }

    /// `/ra dunhunt ...`: what can be done now is done and said, the rest at the next frame.
    pub(super) fn dun_hunt_word(&mut self, words: &[String]) -> String {
        let was = self.dun_hunt.is_busy();
        let dos = self.dun_hunt.word(words);
        if !was && self.dun_hunt.is_busy() {
            self.follow_gives_way();
        }
        self.said_of(dos)
    }

    /// The lines of `dos` to say, the rest carried out as the word's.
    pub(super) fn said_of(&mut self, dos: Vec<Do>) -> String {
        let mut said = Vec::new();
        for d in dos {
            match d {
                Do::Say(line) => said.push(line),
                Do::Log(line) => cat_log!(info, "automation", LogCat::Navigation, "{line}"),
                Do::Clear(route) => self.clear_explore_route(&route),
                Do::Flag(on) => self.set_patrol_flag(on),
                _ => {}
            }
        }
        said.join("\n")
    }

    /// The Patrol key, Patrol On Login and `/ra dunnav-patrol` (`HandleDungeonNavPatrol`):
    /// Explore chosen, the explore; Patrol Follows Monsters on, the hunt making its rounds;
    /// else the fixed lap.
    pub(super) fn want_patrol(&mut self) {
        self.follow_gives_way();
        if self.where_to_hunt.coverage == pyreal_automation::Coverage::Explore {
            self.dun_explore.want_key();
        } else if self.where_to_hunt.follows_monsters {
            self.dun_hunt.want_patrol();
        } else {
            self.dun_patrol.want_start();
        }
    }
}

#[cfg(test)]
#[path = "dun_hunt_tests.rs"]
mod tests;
