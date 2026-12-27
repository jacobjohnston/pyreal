//! RynthAi's dungeon Explore run in the game, ported from the controller in
//! `RynthAiPlugin.DunExplore.cs` (`HandleDunExploreCommand`, `StartDunExplore`, `ResumeDunExplore`,
//! `BuildDunExplore`, `FinishWalk`, `WalkToLeftoverMonster`, `EndDunExplore`, `StartLeverErrand`,
//! `LeverResult`, `TickLeverErrand`, `TickDunExplore`, `CloseStuckOpening`, `ScanShutDoorsInto` and
//! `ScanBlockersInto`). The explore walks every room of the dungeon once as a route walked once,
//! the macro on so fighting, looting and buffing go on as set. The rooms entered are counted from
//! the cells the character stands in, and the rest is laid again when a hazard is sighted, a portal
//! comes into view, a shut door is seen or opens, a thing stands in a doorway or the walk is stuck
//! for good. Shut doors a lever opens are walked round, and at the end the explore walks to the
//! monsters still known, then waits at those doors for a lever or is done. The map is the
//! travel's, so each step that reads it is asked of the travel and goes on when it answers.
//! Places are metres in the landblock's space.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use pyreal_automation::{Place, Route, RouteKind, Waypoint};
use pyreal_navigation::dungeon::explore::EXPLORE_SCAN_MS;
use pyreal_navigation::dungeon::explore_run::{
    dun_explore_info_json, dun_explore_status, lever_name, lever_position, lever_walk, lever_watch,
    parse_lever_args, rebuild_why, resume_check, took, DoorSight, DoorSighting, ExploreObjectClass,
    LeverArgs, LeverArgsError, LeverPhase, LeverWalk, LeverWatch, ResumeCheck, LEVER_ERRAND_MAX_MS,
    PUZZLE_LEVER_WCID,
};
use pyreal_navigation::dungeon::hazards::HazardStore;
use pyreal_navigation::dungeon::patrol::PATROL_OFF_MESSAGE;
use pyreal_navigation::dungeon::{
    BlockerCandidate, DoorCandidate, DunBuildRefusal, DunExploreRun, DunExploreState, ExploreAsk,
    ExploreDoor, LaidRoute, PatrolOutcome, PatrolPoint, StuckAsk,
};

use super::dun_patrol::{patrol_replacement_name, Do, DunPatrol, Facts};

/// What the explore's route is called, as the route list shows it.
pub const ROUTE_NAME: &str = "Dungeon explore";

/// The words the command takes (`DunExploreUsage`).
pub const USAGE: &str = "Usage: /ra dunnav-explore [stop|status|resume|done] | lever <id> [door <id>] [at <x> <y> <z>] [plate]. It walks through every room of this dungeon once, then stops.";

/// The words a lever command takes.
const LEVER_USAGE: &str = "Usage: /ra dunnav-explore lever <id> [door <id>] [at <x> <y> <z>] [plate]  (ids in hex; x y z landblock-local meters)";

/// The line for an explore asked for outdoors (`TryGetDunWorld`).
pub const NOT_IN_DUNGEON: &str =
    "dunnav-explore requires you to be inside a dungeon (cell >= 0x0100).";

/// A thing the client knows, as the explore reads it: its place, 0 cell when not in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenThing {
    pub id: u32,
    pub name: String,
    pub wcid: u32,
    pub class: ExploreObjectClass,
    /// The class as RynthAi names it, for the log.
    pub class_name: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl SeenThing {
    /// The thing of weenie `w`, at `at` when it is in the world, of class `class`.
    #[must_use]
    pub fn new(
        id: u32,
        w: &pyreal_client_model::Weenie,
        at: Option<&pyreal_primitives::Position>,
        class: &str,
    ) -> Self {
        let (cell, x, y, z) = at.map_or((0, 0.0, 0.0, 0.0), |p| {
            (
                p.cell.0,
                f64::from(p.frame.origin.x),
                f64::from(p.frame.origin.y),
                f64::from(p.frame.origin.z),
            )
        });
        Self {
            id,
            name: w.pwd.name.clone(),
            wcid: w.pwd.wcid,
            class: class_of(class),
            class_name: class.to_owned(),
            cell,
            x,
            y,
            z,
        }
    }
}

/// The explore's class of a thing from RynthAi's class name (`AcObjectClass`).
#[must_use]
pub fn class_of(name: &str) -> ExploreObjectClass {
    use ExploreObjectClass as C;
    match name {
        "Monster" => C::Monster,
        "Player" => C::Player,
        "Npc" => C::Npc,
        "Vendor" => C::Vendor,
        "Door" => C::Door,
        "Portal" => C::Portal,
        "Corpse" => C::Corpse,
        "Lifestone" => C::Lifestone,
        "CombatPet" => C::CombatPet,
        _ => C::Other,
    }
}

/// A monster combat would fight, still known when the walk is over (`OutdoorHunt.Candidate`).
#[derive(Debug, Clone, PartialEq)]
pub struct Leftover {
    pub id: u32,
    pub name: String,
    pub cell: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Metres from the character.
    pub distance: f64,
}

/// This frame's facts for the explore beyond the patrol's.
#[derive(Debug, Clone, Default)]
pub struct ExploreFacts {
    /// The route walked once came to its end (`ActiveNavIndex >= Points.Count`).
    pub finished: bool,
    /// The doors the route walk gave up on (the door opener's `NoteExploreDoorRefused`).
    pub given_up_doors: BTreeSet<u32>,
    /// The monsters combat would fight, nearest first (`HuntCandidates`).
    pub monsters: Vec<Leftover>,
}

/// A command waiting for the next frame, which has the world and the travel.
#[derive(Debug, Clone, PartialEq)]
enum Queued {
    /// `/ra dunnav-explore` or `start`.
    Start,
    /// The Patrol key with Explore chosen.
    Key,
    Resume,
    Lever(Vec<String>),
}

/// The reasons a check found, the rest found by the travel (`TickDunExplore`).
#[derive(Debug, Clone, Copy, Default)]
struct Found {
    hazards: bool,
    portal: bool,
    doors: bool,
}

/// What an ask of the travel was for.
#[derive(Debug)]
enum Kind {
    /// The explore's walk laid (`BuildDunExplore`). `fresh` is a run being started, kept only
    /// when the walk is laid. `scan` is a check's rebuild whose reason waits on the doors and
    /// things the travel places, and `stuck` one for a walk stuck for good.
    Build {
        fresh: Option<Box<DunExploreRun>>,
        rebuild: bool,
        why: String,
        scan: Option<Found>,
        stuck: bool,
        doors: Vec<DoorCandidate>,
        things: Vec<BlockerCandidate>,
        entered: i32,
    },
    /// A walk to a lever (`StartLeverErrand`).
    Lever {
        args: LeverArgs,
        name: String,
        at: (f64, f64, f64),
    },
    /// A walk to a monster left, the others to try after it (`WalkToLeftoverMonster`).
    Hunt {
        monster: Leftover,
        rest: Vec<Leftover>,
        known: usize,
    },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    kind: Kind,
    /// The hazard version the ask was laid with.
    hazard_version: u32,
}

/// The explore's state (RynthAi's `_dunExplore` and `_exploreRefusedDoors`).
#[derive(Debug, Default)]
pub struct DunExplore {
    run: Option<DunExploreRun>,
    /// The route installed for the run (`DunExploreRun.Route`): its walk, a walk to a lever or a
    /// monster, or an empty one while it waits at the doors.
    route: Option<Arc<Route>>,
    /// That route as it was laid, and the laid point of each of its points, for the stuck.
    laid: Option<LaidRoute>,
    laid_of: Vec<usize>,
    pending: Option<Pending>,
    queued: Vec<Queued>,
    /// Doors the door opener gave up on, by id, with why, and those already noted.
    refused: BTreeMap<u32, String>,
    refused_seen: BTreeSet<u32>,
    /// The clock and the run at the last frame, for the commands between frames.
    now_ms: i64,
    running: bool,
    /// The server's owners asked for no dungeon patrol here (`ServerPolicy.PatrolOff`).
    pub patrol_off: bool,
}

/// The place `here` in metres.
fn xyz(p: &Place) -> (f64, f64, f64) {
    (f64::from(p.x), f64::from(p.y), f64::from(p.z))
}

/// An object id as RynthAi's monster list keeps it.
const fn signed(id: u32) -> i32 {
    i32::from_ne_bytes(id.to_ne_bytes())
}

/// The route Hunting a route walks for laid `points`, walked once: a doorway point walked tight,
/// each in the cell the travel put it in, and a wait after each room middle the walk scans from
/// (`ExploreScanMs`). With it, the route point of each laid point and the laid point of each
/// route point.
#[must_use]
pub fn route_of_walk(
    points: &[PatrolPoint],
    cells: &[u32],
    fallback_cell: u32,
    waits: &[u32],
) -> (Route, Vec<usize>, Vec<usize>) {
    let mut out = Vec::new();
    let mut route_of = Vec::new();
    let mut laid_of = Vec::new();
    let wait = Duration::from_millis(u64::try_from(EXPLORE_SCAN_MS).unwrap_or(0));
    #[allow(clippy::cast_possible_truncation)]
    for (i, p) in points.iter().enumerate() {
        let cell = cells
            .get(i)
            .copied()
            .filter(|&c| c != 0)
            .unwrap_or(fallback_cell);
        let at = Place {
            cell,
            x: p.x as f32,
            y: p.y as f32,
            z: p.z as f32,
        };
        route_of.push(out.len());
        laid_of.push(i);
        out.push(if p.doorway {
            Waypoint::Doorway(at)
        } else {
            Waypoint::Walk(at)
        });
        if waits.contains(&p.id) {
            laid_of.push(i);
            out.push(Waypoint::Pause(wait));
        }
    }
    (
        Route {
            name: ROUTE_NAME.to_owned(),
            kind: RouteKind::Once,
            points: out,
        },
        route_of,
        laid_of,
    )
}

/// A run's counts for its lines.
fn doors_note(run: &DunExploreRun) -> String {
    if run.doors.is_empty() {
        String::new()
    } else {
        format!(
            ", {} room(s) behind {} shut door(s)",
            run.rooms_behind_doors(),
            run.doors.len()
        )
    }
}

impl DunExplore {
    /// The run, while there is one (`_dunExplore`).
    #[must_use]
    pub const fn run(&self) -> Option<&DunExploreRun> {
        self.run.as_ref()
    }

    /// The route installed for the run.
    #[must_use]
    pub const fn route(&self) -> Option<&Arc<Route>> {
        self.route.as_ref()
    }

    /// Exploring, paused, at the doors or at a lever, or being started.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.run.as_ref().is_some_and(DunExploreRun::active)
            || self
                .queued
                .iter()
                .any(|q| matches!(q, Queued::Start | Queued::Key | Queued::Resume))
            || matches!(
                &self.pending,
                Some(Pending {
                    kind: Kind::Build { rebuild: false, .. },
                    ..
                })
            )
    }

    /// The last explore walked all it could reach.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|r| r.state == DunExploreState::Done)
    }

    /// `radunexplore[]`, `radunexplorerooms[]` and `radunexplorevisited[]` (`DunExploreStatus`).
    #[must_use]
    pub fn status(&self) -> (i32, i32, i32) {
        dun_explore_status(self.run.as_ref())
    }

    /// `radunexploreinfo[]` (`DunExploreInfoJson`).
    #[must_use]
    pub fn info_json(&self) -> String {
        dun_explore_info_json(self.run.as_ref())
    }

    /// Whether the travel's answer `id` is the explore's.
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

    /// The Patrol key with Explore chosen: the explore starts at the next frame, or the one
    /// going carries on.
    pub fn want_key(&mut self) {
        if !self.queued.contains(&Queued::Key) {
            self.queued.push(Queued::Key);
        }
    }

    /// The door opener gave up on door `id` (`NoteExploreDoorRefused`): a shut door to the
    /// explore, looked at on the next tick.
    pub fn note_door_refused(&mut self, id: u32, why: &str) {
        let Some(run) = self.run.as_mut().filter(|r| r.active()) else {
            return;
        };
        if id == 0 {
            return;
        }
        self.refused.insert(id, why.to_owned());
        run.next_check_at = 0;
    }

    /// A start or a resume not laid yet is dropped with everything stopped.
    pub fn cancel_start(&mut self) {
        self.queued.clear();
        if !self.run.as_ref().is_some_and(DunExploreRun::active) {
            self.pending = None;
        }
    }

    /// `/ra dunnav-explore` and what follows it (`HandleDunExploreCommand`). The words that need
    /// the world or the travel wait for the next frame; the rest are answered now.
    pub fn word(&mut self, words: &[String]) -> Vec<Do> {
        let sub = words
            .first()
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let mut out = Vec::new();
        match sub.as_str() {
            "" | "start" => match self.run.as_ref().filter(|r| r.active()) {
                Some(run) => out.push(Do::Say(format!(
                    "DunNav-Explore: already exploring, {} of {} rooms. /ra dunnav-explore stop ends it.",
                    run.entered(),
                    run.rooms()
                ))),
                None => self.queued.push(Queued::Start),
            },
            "resume" => self.queued.push(Queued::Resume),
            "stop" => {
                if self.run.as_ref().is_some_and(DunExploreRun::active) {
                    self.end(
                        DunExploreState::Stopped,
                        "you stopped it",
                        true,
                        self.running,
                        &mut out,
                    );
                } else {
                    out.push(Do::Say(
                        "DunNav-Explore: nothing to stop (no explore running).".to_owned(),
                    ));
                }
            }
            "done" => {
                if self
                    .run
                    .as_ref()
                    .is_some_and(|r| r.state == DunExploreState::AtDoors)
                {
                    self.end(DunExploreState::Done, "", true, self.running, &mut out);
                } else {
                    out.push(Do::Say(
                        "DunNav-Explore: \"done\" ends an explore waiting at shut doors; none is."
                            .to_owned(),
                    ));
                }
            }
            "lever" => self
                .queued
                .push(Queued::Lever(words.get(1..).unwrap_or_default().to_vec())),
            "status" => out.push(Do::Say(self.status_line())),
            _ => out.push(Do::Say(USAGE.to_owned())),
        }
        out
    }

    /// The status line (`DunExploreStatusLine`).
    #[must_use]
    pub fn status_line(&self) -> String {
        let Some(run) = &self.run else {
            return "DunNav-Explore: none yet. /ra dunnav-explore walks through every room of the dungeon you are in.".to_owned();
        };
        let took = took(run.started_at, run.ended_at, self.now_ms);
        let doors = doors_note(run);
        let (e, r) = (run.entered(), run.rooms());
        match run.state {
            DunExploreState::Exploring => format!(
                "DunNav-Explore: exploring dungeon 0x{:04X}, {e} of {r} rooms{doors}, {took}.",
                run.landblock
            ),
            DunExploreState::Paused => format!(
                "DunNav-Explore: paused (macro or navigation off), {e} of {r} rooms{doors}. Start the macro to carry on."
            ),
            DunExploreState::AtDoors => format!(
                "DunNav-Explore: waiting at shut doors, {e} of {r} rooms{doors}. /ra dunnav-explore lever <id> pulls one; /ra dunnav-explore done ends it."
            ),
            DunExploreState::Lever => {
                let (name, lever, phase) = run.errand.as_ref().map_or(
                    (String::new(), 0, ""),
                    |x| (x.lever_name.clone(), x.lever, x.phase.word()),
                );
                format!(
                    "DunNav-Explore: at a lever ({name} 0x{lever:08X}, {phase}), {e} of {r} rooms{doors}."
                )
            }
            DunExploreState::Done => format!(
                "DunNav-Explore: done in dungeon 0x{:04X}, {e} of {r} rooms in {took}{doors}.",
                run.landblock
            ),
            _ => format!(
                "DunNav-Explore: stopped ({}), {e} of {r} rooms{doors}. /ra dunnav-explore resume carries on.",
                run.end_note
            ),
        }
    }

    // ── The tick ─────────────────────────────────────────────────────────────────────────────

    /// One frame (`TickDunExplore`): a command waiting first, then the run.
    pub fn tick(
        &mut self,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
    ) -> Vec<Do> {
        let mut out = Vec::new();
        self.now_ms = f.now_ms;
        self.running = f.running;
        // The doors the route walk gave up on are shut to the explore from now on.
        for id in &x.given_up_doors {
            if self.refused_seen.insert(*id) {
                self.note_door_refused(*id, "wouldn't open");
            }
        }
        if self.patrol_off && self.is_active() {
            self.queued.clear();
            self.pending = None;
            if self.run.as_ref().is_some_and(DunExploreRun::active) {
                self.end(
                    DunExploreState::Stopped,
                    "the server does not allow Dungeon Patrol here",
                    true,
                    f.running,
                    &mut out,
                );
            } else if f.flag {
                out.push(Do::Flag(false));
            }
            out.push(Do::Say(PATROL_OFF_MESSAGE.to_owned()));
            return out;
        }
        // The travel lays the walk off the frame: nothing more is decided until it answers, but
        // the rooms entered meanwhile count.
        if self.pending.is_some() {
            if let (Some(run), Some(h)) = (self.run.as_mut(), f.here) {
                if run.active() {
                    run.tick_cell(h.cell);
                }
            }
            return out;
        }
        if !self.queued.is_empty() {
            let q = self.queued.remove(0);
            match q {
                Queued::Start => self.start(f, patrol, store, &mut out),
                Queued::Key => self.key(f, patrol, store, &mut out),
                Queued::Resume => self.resume(f, patrol, store, &mut out),
                Queued::Lever(args) => self.start_lever(&args, f, patrol, store, &mut out),
            }
            return out;
        }
        let Some(mut run) = self.run.take() else {
            return out;
        };
        if run.active() {
            self.tick_run(&mut run, f, x, patrol, store, &mut out);
        }
        // A start under way keeps its own run.
        if self.run.is_none() {
            self.run = Some(run);
        }
        out
    }

    /// The running explore's frame (`TickDunExplore`).
    #[allow(clippy::too_many_lines)]
    fn tick_run(
        &mut self,
        run: &mut DunExploreRun,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        // Another route took the explore's place (a route file, a meta's route, the patrol), or
        // navigation was ended: it ends, and that route stays.
        let ours = matches!((&self.route, &f.hunt_route), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if !ours {
            let patrol_route = patrol.is_active()
                && matches!((patrol.route(), &f.hunt_route), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
            let note = if f.hunt_route.is_none() {
                "navigation was ended".to_owned()
            } else if patrol_route {
                "the dungeon patrol is the route now".to_owned()
            } else {
                format!("{} is the route now", patrol_replacement_name(&f.nav_path))
            };
            self.end_run(run, DunExploreState::Stopped, &note, false, f.running, out);
            return;
        }
        let Some(here) = f.here.filter(|h| h.cell != 0) else {
            return;
        };
        if !run.tick_cell(here.cell) {
            self.end_run(
                run,
                DunExploreState::Stopped,
                "you left the dungeon",
                true,
                f.running,
                out,
            );
            return;
        }
        if run.state == DunExploreState::Lever && run.errand.is_some() {
            self.tick_lever(run, here, f, x, patrol, store, out);
            return;
        }
        let now = f.now_ms;
        if run.state == DunExploreState::AtDoors {
            // A shut door that opens, its lever pulled by someone or open by itself: the walk
            // goes through it.
            if !run.check_due(now) {
                return;
            }
            let (opened, _) = self.scan_doors(run, run.landblock, &f.world.doors(), false, out);
            if let Some(first) = opened.first() {
                run.prefer_behind(&opened);
                out.push(Do::Say(format!(
                    "DunNav-Explore: {} 0x{:08X} is open. Going through it first.",
                    first.name, first.id
                )));
                run.state = DunExploreState::Exploring;
                self.rebuild(run, "a shut door opened", f, patrol, store, out);
            }
            return;
        }

        let walk_over = self.route.as_ref().is_none_or(|r| r.points.is_empty()) || x.finished;
        if walk_over {
            // The walk is over: a second look for the rooms it went past without entering.
            if let Some(left) = run.sweep_again() {
                out.push(Do::Say(format!(
                    "DunNav-Explore: {left} room(s) passed by without going in. Going back for them."
                )));
                self.rebuild(run, "rooms missed", f, patrol, store, out);
                return;
            }
            self.finish_walk(run, f, x, patrol, store, out);
            return;
        }

        if !run.set_running(f.running, f.route_on) {
            return;
        }

        // Stuck for good where the map says the way is open: that opening is closed and the
        // rest laid round it.
        if let Some((idx, why)) = f.given_up.last() {
            if run.may_close_stuck() {
                if let Some(laid) = &self.laid {
                    let stuck = StuckAsk {
                        route: laid.clone(),
                        active_idx: self.laid_of.get(*idx).copied().unwrap_or(*idx),
                        cell: here.cell,
                        at: xyz(&here),
                        count: run.stuck_notes.len(),
                        things: f.world.things(u16::try_from(run.landblock).unwrap_or(0)),
                        note: if why.is_empty() {
                            String::new()
                        } else {
                            format!(" ({why})")
                        },
                    };
                    self.ask_build(
                        run,
                        true,
                        "couldn't get through",
                        None,
                        (Vec::new(), Vec::new()),
                        Some(stuck),
                        f,
                        patrol,
                        store,
                        out,
                    );
                    return;
                }
            }
        }

        let mut found = Found {
            hazards: patrol.hazards.hazard_version()
                != u32::try_from(run.hazard_version).unwrap_or(0),
            ..Found::default()
        };
        let mut candidates = (Vec::new(), Vec::new());
        if run.check_due(now) {
            found.portal = self.portal_appeared(run, f, patrol, out);
            let lb = run.landblock;
            let (opened, doors) = self.scan_doors(run, lb, &f.world.doors(), true, out);
            if !opened.is_empty() {
                run.prefer_behind(&opened);
                found.doors = true;
            }
            candidates = (doors, scan_blockers(run, lb, &f.world.seen()));
        }
        if !found.hazards
            && !found.portal
            && !found.doors
            && candidates.0.is_empty()
            && candidates.1.is_empty()
        {
            return;
        }
        self.ask_build(
            run,
            true,
            "",
            Some(found),
            candidates,
            None,
            f,
            patrol,
            store,
            out,
        );
    }

    /// A portal the walk wasn't laid round is in view (`ExplorePortalAppeared`).
    fn portal_appeared(
        &self,
        run: &DunExploreRun,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        out: &mut Vec<Do>,
    ) -> bool {
        let lb = u16::try_from(run.landblock).unwrap_or(0);
        for p in patrol.portals_seen(lb, f, out) {
            if run.portal_ids.contains(&p.id) {
                continue;
            }
            out.push(Do::Log(format!(
                "DunNav-Explore: portal 0x{:08X} '{}' came into view at ({:.1},{:.1},{:.1}) cell {:08X}: laying the rest round it",
                p.id, p.name, p.x, p.y, p.z, p.cell
            )));
            return true;
        }
        false
    }

    /// The doors seen in the run's dungeon (`ScanShutDoorsInto` without the map): the run's
    /// shut doors that show open, taken off, and with `new` the doors newly shut to the
    /// character, for the travel to place.
    fn scan_doors(
        &mut self,
        run: &mut DunExploreRun,
        lb: u32,
        doors: &[DoorSighting],
        new: bool,
        out: &mut Vec<Do>,
    ) -> (Vec<ExploreDoor>, Vec<DoorCandidate>) {
        let mut opened = Vec::new();
        let mut candidates = Vec::new();
        if lb == 0 {
            return (opened, candidates);
        }
        for s in doors {
            let refused = self.refused.get(&s.id).cloned();
            match run.door_sighted(s, lb, refused.as_deref()) {
                DoorSight::Opened(d) => {
                    self.refused.remove(&s.id);
                    out.push(Do::Log(format!(
                        "DunNav-Explore: shut door 0x{:08X} '{}' is open now",
                        d.id, d.name
                    )));
                    opened.push(d);
                }
                DoorSight::Candidate(why) if new => candidates.push(DoorCandidate {
                    sighting: s.clone(),
                    why,
                }),
                _ => {}
            }
        }
        (opened, candidates)
    }

    // ── Laying the walk ──────────────────────────────────────────────────────────────────────

    /// `/ra dunnav-explore` with none going (`StartDunExplore`): a new run, the doors and things
    /// of this dungeon looked at, and its walk laid.
    fn start(
        &mut self,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let mut run = DunExploreRun::new(f.now_ms);
        let Some(here) = f.here else {
            out.push(Do::Say(
                "DunNav-Explore: your character is not in the world.".to_owned(),
            ));
            return;
        };
        if here.cell & 0xFFFF < 0x0100 {
            out.push(Do::Say(NOT_IN_DUNGEON.to_owned()));
            if f.flag {
                out.push(Do::Flag(false));
            }
            return;
        }
        // The scan reads the dungeon the character is in.
        let lb = here.cell >> 16;
        let (_, doors) = self.scan_doors(&mut run, lb, &f.world.doors(), true, out);
        let things = scan_blockers(&run, lb, &f.world.seen());
        self.ask_build(
            &mut run,
            false,
            "",
            None,
            (doors, things),
            None,
            f,
            patrol,
            store,
            out,
        );
        // The run is kept only once its walk is laid.
        if let Some(Pending {
            kind: Kind::Build { fresh, .. },
            ..
        }) = &mut self.pending
        {
            *fresh = Some(Box::new(run));
        }
    }

    /// The Patrol key with Explore chosen: a new explore, or the one going carries on with the
    /// macro and the route walk on again.
    fn key(
        &mut self,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        match self.run.as_ref().filter(|r| r.active()) {
            Some(run) => {
                if run.state == DunExploreState::Paused {
                    out.push(Do::TurnOn);
                }
                out.push(Do::Say(format!(
                    "DunNav-Explore: already exploring, {} of {} rooms. /ra dunnav-explore stop ends it.",
                    run.entered(),
                    run.rooms()
                )));
            }
            None => self.start(f, patrol, store, out),
        }
    }

    /// `/ra dunnav-explore resume` (`ResumeDunExplore`): the last explore, in this dungeon,
    /// carries on with the rooms entered and the shut doors kept.
    fn resume(
        &mut self,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let lb = f
            .here
            .filter(|h| h.cell & 0xFFFF >= 0x0100)
            .map_or(0, |h| h.cell >> 16);
        match resume_check(self.run.as_ref(), lb) {
            ResumeCheck::Nothing => out.push(Do::Say(
                "DunNav-Explore: nothing to resume in this dungeon; /ra dunnav-explore starts one."
                    .to_owned(),
            )),
            ResumeCheck::AlreadyExploring => {
                if let Some(run) = &self.run {
                    out.push(Do::Say(format!(
                        "DunNav-Explore: already exploring, {} of {} rooms.",
                        run.entered(),
                        run.rooms()
                    )));
                }
            }
            ResumeCheck::Resume => {
                let Some(mut run) = self.run.take() else {
                    return;
                };
                run.prepare_resume();
                let (_, doors) = self.scan_doors(&mut run, lb, &f.world.doors(), true, out);
                let things = scan_blockers(&run, lb, &f.world.seen());
                self.ask_build(
                    &mut run,
                    false,
                    "resume",
                    None,
                    (doors, things),
                    None,
                    f,
                    patrol,
                    store,
                    out,
                );
                self.run = Some(run);
            }
        }
    }

    /// The rest laid again for `why`.
    fn rebuild(
        &mut self,
        run: &mut DunExploreRun,
        why: &str,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        self.ask_build(
            run,
            true,
            why,
            None,
            (Vec::new(), Vec::new()),
            None,
            f,
            patrol,
            store,
            out,
        );
    }

    /// Ask the travel for the explore's walk from where the character stands over the rooms not
    /// entered (`BuildDunExplore`'s first half, `TryBuildDunPatrol` with the run).
    #[allow(clippy::too_many_arguments)]
    fn ask_build(
        &mut self,
        run: &mut DunExploreRun,
        rebuild: bool,
        why: &str,
        scan: Option<Found>,
        candidates: (Vec<DoorCandidate>, Vec<BlockerCandidate>),
        stuck: Option<StuckAsk>,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let Some(here) = f.here else {
            return;
        };
        run.note_start_cell(here.cell, rebuild);
        let mut ask = patrol.base_ask(here, f, store, out);
        ask.stuck_edges.clone_from(&run.stuck_edges);
        ask.stuck_spots.clone_from(&run.stuck_spots);
        let is_stuck = stuck.is_some();
        ask.stuck = stuck;
        let (doors, things) = candidates;
        ask.explore = Some(ExploreAsk {
            visited_cells: run.visited_cells.clone(),
            prefer_cells: run.prefer_cells.clone(),
            blocked_edges: run.blocked_edges.clone(),
            door_edges: run.door_edges.clone(),
            doors: run.doors.iter().cloned().collect(),
            door_candidates: doors.clone(),
            blocker_candidates: things.clone(),
            target: None,
        });
        let entered = run.entered();
        self.pending = Some(Pending {
            id: 0,
            kind: Kind::Build {
                fresh: None,
                rebuild,
                why: why.to_owned(),
                scan,
                stuck: is_stuck,
                doors,
                things,
                entered,
            },
            hazard_version: patrol.hazards.hazard_version(),
        });
        out.push(Do::Ask(Box::new(ask)));
    }

    /// Ask the travel for a walk to `at` with the openings `closed` shut.
    #[allow(clippy::too_many_arguments)]
    fn ask_walk(
        &mut self,
        kind: Kind,
        at: (f64, f64, f64),
        closed: (BTreeSet<u64>, BTreeSet<u64>, BTreeSet<u64>),
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) -> bool {
        let Some(here) = f.here else {
            return false;
        };
        let mut ask = patrol.base_ask(here, f, store, out);
        let (doors, stuck, blocked) = closed;
        ask.stuck_edges = stuck;
        ask.explore = Some(ExploreAsk {
            door_edges: doors,
            blocked_edges: blocked,
            target: Some(at),
            ..ExploreAsk::default()
        });
        self.pending = Some(Pending {
            id: 0,
            kind,
            hazard_version: patrol.hazards.hazard_version(),
        });
        out.push(Do::Ask(Box::new(ask)));
        true
    }

    /// The travel answered ask `id`.
    pub fn answered(
        &mut self,
        id: u64,
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        x: &ExploreFacts,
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
        match p.kind {
            Kind::Build {
                fresh,
                rebuild,
                why,
                scan,
                stuck,
                doors,
                things,
                entered,
            } => {
                let (mut run, is_fresh) = match fresh {
                    Some(r) => (*r, true),
                    None => match self.run.take() {
                        Some(r) => (r, false),
                        None => return out,
                    },
                };
                // Stopped meanwhile: nothing more to lay. A resume lays the walk of a run that
                // ended.
                if is_fresh || run.active() || (!rebuild && why == "resume") {
                    let b = Built {
                        rebuild,
                        why,
                        scan,
                        stuck,
                        doors,
                        things,
                        entered,
                        hazard_version: p.hazard_version,
                    };
                    let keep =
                        self.build_answered(&mut run, &b, outcome, f, x, patrol, store, &mut out);
                    if is_fresh && !keep {
                        return out;
                    }
                }
                self.run = Some(run);
            }
            Kind::Lever { args, name, at } => {
                let Some(mut run) = self.run.take() else {
                    return out;
                };
                if run.active() {
                    self.lever_answered(
                        &mut run, &args, &name, at, outcome, f, patrol, store, &mut out,
                    );
                }
                if self.run.is_none() {
                    self.run = Some(run);
                }
            }
            Kind::Hunt {
                monster,
                rest,
                known,
            } => {
                let Some(mut run) = self.run.take() else {
                    return out;
                };
                if run.active() {
                    self.hunt_answered(
                        &mut run, monster, rest, known, outcome, f, x, patrol, store, &mut out,
                    );
                }
                if self.run.is_none() {
                    self.run = Some(run);
                }
            }
        }
        out
    }

    /// A walk laid (`BuildDunExplore`'s second half, with `ScanShutDoorsInto`,
    /// `ScanBlockersInto` and `CloseStuckOpening`'s use of what the travel placed). False when a
    /// run being started is not kept.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn build_answered(
        &mut self,
        run: &mut DunExploreRun,
        b: &Built,
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) -> bool {
        let answer = outcome.explore.clone().unwrap_or_default();
        let (placed_doors, placed_things) = place(run, b, &answer, out);

        // What it was stuck at, closed (`CloseStuckOpening`). Nothing found: the walk goes on.
        if b.stuck {
            let Some(s) = &outcome.stuck else {
                return true;
            };
            if let Some(spot) = &s.spot {
                run.note_stuck_spot(spot.clone(), &s.note);
                out.push(Do::Say(format!(
                    "DunNav-Explore: couldn't get past something at {} (not on the dungeon map). Walking round that spot.",
                    s.note
                )));
            } else {
                for n in run.note_stuck_opening(s.keys.iter().copied(), &s.note, &s.in_doorway) {
                    out.push(Do::Log(format!(
                        "DunNav-Explore: '{n}' stood in the doorway it couldn't get through: each other '{n}' in a doorway is walked round"
                    )));
                }
                out.push(Do::Say(format!(
                    "DunNav-Explore: couldn't get past something between {} (not on the dungeon map). Going round it; rooms only that way are left out.",
                    s.note
                )));
            }
        }

        // A check's rebuild: its reason, now that the travel placed the doors and things.
        let why = match b.scan {
            Some(found) => {
                match rebuild_why(
                    found.hazards,
                    found.portal,
                    false,
                    found.doors || placed_doors,
                    placed_things,
                ) {
                    Some(w) => w.to_owned(),
                    None => return true,
                }
            }
            None => b.why.clone(),
        };
        let resume = why == "resume";

        let built = match &outcome.result {
            Ok(built) => built,
            Err((refusal, line)) => {
                if !b.rebuild {
                    if !line.is_empty() {
                        out.push(Do::Say(line.clone()));
                    }
                    if f.flag && !resume {
                        out.push(Do::Flag(false));
                    }
                    return false;
                }
                // Out of the dungeon, or no walk from here: it ends. The map not ready: the old
                // walk goes on.
                if matches!(
                    refusal,
                    DunBuildRefusal::NotInDungeon
                        | DunBuildRefusal::Policy
                        | DunBuildRefusal::EmptyRoute
                ) {
                    let note = if *refusal == DunBuildRefusal::Policy {
                        "the server does not allow Dungeon Patrol here"
                    } else {
                        "no walk from here"
                    };
                    self.end_run(run, DunExploreState::Stopped, note, true, f.running, out);
                }
                out.push(Do::Log(format!(
                    "DunNav-Explore: rebuild ({why}) not laid: {line}"
                )));
                // The walk was over: the rest of its end.
                if why == "rooms missed" && run.active() && run.state != DunExploreState::AtDoors {
                    self.finish_walk(run, f, x, patrol, store, out);
                }
                return true;
            }
        };

        let here = f.here.map_or(0, |h| h.cell);
        // The lava and acid floor cells go in with the rest (`SeedSurfaceHazards`). A hazard
        // sighted while the travel laid the walk is still to be gone round.
        let before = patrol.hazards.hazard_version();
        patrol
            .hazards
            .seed_surface_hazards(built.surface_hazards.iter().copied());
        let version = if before == b.hazard_version {
            patrol.hazards.hazard_version()
        } else {
            b.hazard_version
        };
        run.take_plan(
            built.plan.clone().unwrap_or_default(),
            u32::from(built.landblock),
            i32::try_from(version).unwrap_or(i32::MAX),
            built.portals.iter().map(|p| p.id),
            f.now_ms,
            here,
        );
        // The rooms behind each shut door, measured on this plan (`MeasureDoorsBehind`).
        for m in &answer.doors {
            if let Some(d) = run.doors.iter_mut().find(|d| d.id == m.id) {
                d.cells_behind.clone_from(&m.cells_behind);
                d.rooms_behind = m.rooms_behind;
            }
        }

        if built.route.points.is_empty() {
            // Every room it can walk to is entered: done, or waiting at the shut doors.
            if run.nothing_left_is_done(b.rebuild, resume) {
                run.state = DunExploreState::Done;
                run.ended_at = f.now_ms;
                let rooms = run.rooms();
                out.push(Do::Say(format!(
                    "DunNav-Explore: nothing to walk to: {rooms} room(s) here, and you are in {}.",
                    if rooms == 1 { "it" } else { "all of them" }
                )));
                if f.flag {
                    out.push(Do::Flag(false));
                }
                return true;
            }
            self.finish_walk(run, f, x, patrol, store, out);
            return true;
        }

        if b.rebuild {
            out.push(Do::Route(true));
        } else {
            out.push(Do::TurnOn);
            // A dungeon patrol running stands down without its line: the explore is the route.
            patrol.stand_down();
        }
        let (route, route_of, laid_of) = route_of_walk(
            &built.route.points,
            &outcome.cells,
            built.start_cell,
            &run.plan.scan_waits,
        );
        let route = Arc::new(route);
        let start = route_of.get(built.start_idx).copied().unwrap_or(0);
        out.push(Do::Install {
            route: Arc::clone(&route),
            start,
        });
        let n = route.points.len();
        self.route = Some(route);
        self.laid = Some(built.route.clone());
        self.laid_of = laid_of;
        run.installed();

        let left = run.rooms() - run.entered();
        let layout = if run.plan.by_room {
            ""
        } else {
            " (dungeon map not loaded yet: cell by cell, rooms once it is)"
        };
        let how = if b.rebuild {
            format!("relaid ({why})")
        } else if resume {
            "resumed".to_owned()
        } else {
            "started".to_owned()
        };
        out.push(Do::Log(format!(
            "DunNav-Explore: {how} in 0x{:04X}: {n} points from {start}, {} of {} rooms entered, {} to go{layout}, sweep {}, {} shut door(s) ({} rooms behind){}",
            run.landblock,
            run.entered(),
            run.rooms(),
            run.plan.order.len(),
            run.sweeps,
            run.doors.len(),
            run.rooms_behind_doors(),
            if run.prefer_cells.is_empty() {
                ""
            } else {
                ", behind the opened door first"
            }
        )));
        if !b.rebuild {
            let hazards = built.hazards.as_ref().map_or(0, BTreeSet::len);
            let hazard_note = if hazards > 0 {
                format!(", {hazards} lava/acid cell(s) left out")
            } else {
                String::new()
            };
            let portal_note = if built.portals.is_empty() {
                String::new()
            } else {
                format!(", kept out of {} portal(s)", built.portals.len())
            };
            let door_note = if run.doors.is_empty() {
                String::new()
            } else {
                format!(", round {} shut door(s)", run.doors.len())
            };
            out.push(Do::Say(format!(
                "DunNav-Explore: {left} room(s) to walk through{layout}, {n} waypoints{hazard_note}{portal_note}{door_note}. {}; it stops at the end. Fighting, looting and buffing follow your settings.",
                if resume { "Exploring again" } else { "Exploring" }
            )));
            if !f.flag {
                out.push(Do::Flag(true));
            }
        } else if why == "new hazard" {
            out.push(Do::Say(format!(
                "DunNav-Explore: new hazard sighted. Rerouted around it ({} of {} rooms entered).",
                b.entered,
                run.rooms()
            )));
        }
        true
    }

    // ── The end of the walk ──────────────────────────────────────────────────────────────────

    /// The walk is over (`FinishWalk`): the monsters still in the dungeon walked to, then
    /// waiting at the shut doors with rooms behind them, else done.
    fn finish_walk(
        &mut self,
        run: &mut DunExploreRun,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        if self.walk_to_leftover(run, f, x, patrol, store, out) {
            return;
        }
        self.wait_or_done(run, f.running, out);
    }

    /// No monster to walk to: waiting at the shut doors, else done (`FinishWalk`).
    fn wait_or_done(&mut self, run: &mut DunExploreRun, running: bool, out: &mut Vec<Do>) {
        let blocking: Vec<ExploreDoor> = run.blocking_doors().into_iter().cloned().collect();
        if blocking.is_empty() {
            self.end_run(run, DunExploreState::Done, "", true, running, out);
            return;
        }
        // Navigation off, and an empty route of its own, so the explore keeps owning it while
        // it waits.
        let empty = Arc::new(Route {
            name: ROUTE_NAME.to_owned(),
            kind: RouteKind::Once,
            points: Vec::new(),
        });
        out.push(Do::Install {
            route: Arc::clone(&empty),
            start: 0,
        });
        out.push(Do::Route(false));
        self.route = Some(empty);
        self.laid = None;
        self.laid_of.clear();
        // Said once per set of doors: a lever that didn't do it comes back here quietly.
        if !run.wait_at_doors() {
            return;
        }
        let mut list = blocking
            .iter()
            .take(4)
            .map(|d| format!("{} 0x{:08X} ({})", d.name, d.id, d.rooms_behind))
            .collect::<Vec<_>>()
            .join(", ");
        if blocking.len() > 4 {
            list.push_str(", ...");
        }
        out.push(Do::Log(format!(
            "DunNav-Explore: at the shut doors in 0x{:04X}: {}",
            run.landblock,
            blocking
                .iter()
                .map(|d| format!(
                    "0x{:08X} '{}' {}, {} rooms, cell {:08X}",
                    d.id, d.name, d.why, d.rooms_behind, d.cell
                ))
                .collect::<Vec<_>>()
                .join("; ")
        )));
        out.push(Do::Say(format!(
            "DunNav-Explore: every room it can walk to is done ({} of {}); {} room(s) are behind {} shut door(s): {list}. /ra dunnav-explore lever <id> pulls a lever; /ra dunnav-explore done ends it.",
            run.entered(),
            run.rooms(),
            run.rooms_behind_doors(),
            blocking.len()
        )));
    }

    /// The sweep at the end (`WalkToLeftoverMonster`): a monster combat would fight still in
    /// this dungeon is walked to, the nearest first, each once, up to four tried a time. True
    /// when a walk to one was asked for.
    fn walk_to_leftover(
        &mut self,
        run: &mut DunExploreRun,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) -> bool {
        if !run.may_hunt(f.running) {
            return false;
        }
        let left: Vec<Leftover> = x
            .monsters
            .iter()
            .filter(|m| run.is_leftover(signed(m.id), m.cell))
            .cloned()
            .collect();
        let known = left.len();
        let tries: Vec<Leftover> = left.into_iter().take(4).collect();
        self.ask_hunt(run, tries, known, f, patrol, store, out)
    }

    /// The first of `tries` walked to, the rest kept for when it can't be.
    #[allow(clippy::too_many_arguments)]
    fn ask_hunt(
        &mut self,
        run: &mut DunExploreRun,
        mut tries: Vec<Leftover>,
        known: usize,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) -> bool {
        // The client's place for it, in this dungeon.
        tries.retain(|m| m.cell >> 16 == run.landblock);
        if tries.is_empty() {
            return false;
        }
        let monster = tries.remove(0);
        run.hunt_tried.insert(signed(monster.id));
        let at = (monster.x, monster.y, monster.z);
        let closed = (
            run.door_edges.clone(),
            run.stuck_edges.clone(),
            run.blocked_edges.clone(),
        );
        self.ask_walk(
            Kind::Hunt {
                monster,
                rest: tries,
                known,
            },
            at,
            closed,
            f,
            patrol,
            store,
            out,
        )
    }

    /// The walk to a monster left, answered (`WalkToLeftoverMonster`).
    #[allow(clippy::too_many_arguments)]
    fn hunt_answered(
        &mut self,
        run: &mut DunExploreRun,
        monster: Leftover,
        rest: Vec<Leftover>,
        known: usize,
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let walk = outcome.explore.as_ref().and_then(|a| a.walk.clone());
        match walk {
            // No map to walk by: no hunting.
            None => self.wait_or_done(run, f.running, out),
            Some(Err(error)) => {
                out.push(Do::Log(format!(
                    "DunNav-Explore: '{}' 0x{:08X} in cell {:08X} is still here but can't be walked to ({error}): left",
                    monster.name, monster.id, monster.cell
                )));
                if !self.ask_hunt(run, rest, known, f, patrol, store, out) {
                    self.wait_or_done(run, f.running, out);
                }
            }
            Some(Ok(w)) => {
                let _ = x;
                run.hunt_walks += 1;
                let (route, _, laid_of) =
                    route_of_walk(&w.route.points, &w.cells, monster.cell, &[]);
                let route = Arc::new(route);
                out.push(Do::Install {
                    route: Arc::clone(&route),
                    start: 0,
                });
                out.push(Do::Route(true));
                let n = route.points.len();
                self.route = Some(route);
                self.laid = Some(w.route.clone());
                self.laid_of = laid_of;
                let more = known.saturating_sub(1);
                out.push(Do::Log(format!(
                    "DunNav-Explore: the walk is over and '{}' 0x{:08X} is still here, {:.0} m away in cell {:08X}: walking to it ({n} points; {more} more known)",
                    monster.name, monster.id, monster.distance, monster.cell
                )));
                out.push(Do::Say(format!(
                    "DunNav-Explore: {} is still in the dungeon ({:.0} m). Going after it{}",
                    monster.name,
                    monster.distance,
                    if more > 0 {
                        format!("; {more} more after that.")
                    } else {
                        ".".to_owned()
                    }
                )));
            }
        }
    }

    /// Ends the explore done or stopped, one line in chat (`EndDunExplore`). With `clear` its
    /// route is taken off and Hunting a route switched off, unless another route took its place.
    pub fn end(
        &mut self,
        state: DunExploreState,
        note: &str,
        clear: bool,
        running: bool,
        out: &mut Vec<Do>,
    ) {
        let Some(mut run) = self.run.take() else {
            return;
        };
        self.end_run(&mut run, state, note, clear, running, out);
        self.run = Some(run);
    }

    fn end_run(
        &mut self,
        run: &mut DunExploreRun,
        state: DunExploreState,
        note: &str,
        clear: bool,
        running: bool,
        out: &mut Vec<Do>,
    ) {
        if !run.end(state, note, self.now_ms) {
            return;
        }
        if clear {
            if let Some(r) = &self.route {
                out.push(Do::Clear(Arc::clone(r)));
            }
        }
        let left = run.rooms() - run.entered();
        let took = took(run.started_at, run.ended_at, self.now_ms);
        let state_word = if state == DunExploreState::Done {
            "Done"
        } else {
            "Stopped"
        };
        out.push(Do::Log(format!(
            "DunNav-Explore: {state_word} ({note}) in 0x{:04X}: {} of {} rooms, {took}, sweeps {}, {} shut door(s) ({} rooms behind)",
            run.landblock,
            run.entered(),
            run.rooms(),
            run.sweeps,
            run.doors.len(),
            run.rooms_behind_doors()
        )));
        if state == DunExploreState::Done {
            let missed = if left > 0 {
                format!(" ({left} couldn't be reached)")
            } else {
                String::new()
            };
            let behind = run.rooms_behind_doors();
            let doors = if behind > 0 {
                format!(
                    "; {behind} more behind {} shut door(s)",
                    run.doors.iter().filter(|d| d.rooms_behind > 0).count()
                )
            } else {
                String::new()
            };
            out.push(Do::Say(format!(
                "DunNav-Explore: done, {} of {} rooms in {took}{missed}{doors}. Navigation is off. {}",
                run.entered(),
                run.rooms(),
                if running {
                    "The macro is still on and fights and loots as set."
                } else {
                    "The macro is off."
                }
            )));
        } else {
            out.push(Do::Say(format!(
                "DunNav-Explore stopped ({note}): {} of {} rooms entered.{}",
                run.entered(),
                run.rooms(),
                if clear && running {
                    " Navigation is off. The macro is still on."
                } else {
                    ""
                }
            )));
        }
        out.push(Do::Flag(false));
    }

    // ── Levers ───────────────────────────────────────────────────────────────────────────────

    /// `/ra dunnav-explore lever <id> [door <id>] [at <x> <y> <z>] [plate]`
    /// (`StartLeverErrand`): the walk to the lever asked for.
    fn start_lever(
        &mut self,
        args: &[String],
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let Some(mut run) = self.run.take() else {
            out.push(Do::Say("DunNav-Explore: a lever is pulled for an explore; none is running (/ra dunnav-explore starts one).".to_owned()));
            return;
        };
        self.lever_errand(&mut run, args, f, patrol, store, out);
        if self.run.is_none() {
            self.run = Some(run);
        }
    }

    fn lever_errand(
        &mut self,
        run: &mut DunExploreRun,
        args: &[String],
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        if !run.active() {
            out.push(Do::Say("DunNav-Explore: a lever is pulled for an explore; none is running (/ra dunnav-explore starts one).".to_owned()));
            return;
        }
        if run.state == DunExploreState::Lever {
            out.push(Do::Say(format!(
                "DunNav-Explore: already at a lever (0x{:08X}).",
                run.errand.as_ref().map_or(0, |e| e.lever)
            )));
            return;
        }
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let a = match parse_lever_args(&words) {
            Ok(a) => a,
            Err(LeverArgsError::Usage) => {
                out.push(Do::Say(LEVER_USAGE.to_owned()));
                return;
            }
            Err(LeverArgsError::NotPart(w)) => {
                out.push(Do::Say(format!(
                    "DunNav-Explore: \"{w}\" isn't part of a lever command. {USAGE}"
                )));
                return;
            }
        };
        let (lever, door) = (a.lever, a.door);
        let seen = f.world.object(lever);
        // A Thread puzzle lever is never pulled: a wrong pull resets the puzzle, and three in an
        // hour ban the connection from Threads.
        if seen.as_ref().is_some_and(|s| s.wcid == PUZZLE_LEVER_WCID) {
            self.lever_result(
                run,
                format!("puzzle {lever:08X} {door:08X}"),
                &format!("0x{lever:08X} is a Thread puzzle lever: the explore never pulls one (wrong pulls ban you from Threads)"),
                f,
                patrol,
                store,
                out,
            );
            return;
        }
        let name = lever_name(seen.as_ref().map(|s| s.name.as_str()), a.plate);
        let client = seen
            .as_ref()
            .filter(|s| s.cell != 0)
            .map(|s| (s.cell, s.x, s.y, s.z));
        let Some(at) = lever_position(client, run.landblock, a.at) else {
            self.lever_result(
                run,
                format!("notfound {lever:08X} {door:08X}"),
                &format!(
                    "lever 0x{lever:08X} isn't in view and no position was given (at <x> <y> <z>)"
                ),
                f,
                patrol,
                store,
                out,
            );
            return;
        };
        let closed = (run.door_edges.clone(), BTreeSet::new(), BTreeSet::new());
        self.ask_walk(
            Kind::Lever { args: a, name, at },
            at,
            closed,
            f,
            patrol,
            store,
            out,
        );
    }

    /// The walk to a lever, answered (`StartLeverErrand`'s second half).
    #[allow(clippy::too_many_arguments)]
    fn lever_answered(
        &mut self,
        run: &mut DunExploreRun,
        a: &LeverArgs,
        name: &str,
        at: (f64, f64, f64),
        outcome: &PatrolOutcome,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let (lever, door) = (a.lever, a.door);
        let walk = outcome.explore.as_ref().and_then(|x| x.walk.clone());
        let w = match walk {
            None => {
                if let Err((_, line)) = &outcome.result {
                    if !line.is_empty() {
                        out.push(Do::Say(line.clone()));
                    }
                }
                return;
            }
            Some(Err(error)) => {
                self.lever_result(
                    run,
                    format!("unreachable {lever:08X} {door:08X}"),
                    &format!("{name} 0x{lever:08X} can't be walked to from here ({error})"),
                    f,
                    patrol,
                    store,
                    out,
                );
                return;
            }
            Some(Ok(w)) => w,
        };
        if f.running {
            out.push(Do::Route(true));
        } else {
            out.push(Do::TurnOn);
        }
        let cell = f.here.map_or(0, |h| h.cell);
        let (route, _, laid_of) = route_of_walk(&w.route.points, &w.cells, cell, &[]);
        let route = Arc::new(route);
        out.push(Do::Install {
            route: Arc::clone(&route),
            start: 0,
        });
        let n = route.points.len();
        self.route = Some(route);
        self.laid = Some(w.route.clone());
        self.laid_of = laid_of;
        run.begin_lever_errand(a, name, at, f.now_ms);
        let for_door = match run.doors.get(door) {
            Some(d) if door != 0 => format!(
                " for {} 0x{door:08X} ({} room(s) behind it)",
                d.name, d.rooms_behind
            ),
            _ if door != 0 => format!(" for door 0x{door:08X}"),
            _ => String::new(),
        };
        out.push(Do::Log(format!(
            "DunNav-Explore: lever errand: {name} 0x{lever:08X}{for_door} at ({:.1},{:.1},{:.1}){}, {n} points, {:.0} m",
            at.0,
            at.1,
            at.2,
            if a.plate { " (a plate: stepped on)" } else { "" },
            w.metres
        )));
        out.push(Do::Say(format!(
            "DunNav-Explore: going to {} {name} 0x{lever:08X}{for_door}, {:.0} m.",
            if a.plate { "step on" } else { "pull" },
            w.metres
        )));
    }

    /// A lever that didn't do it (`LeverResult`): the result kept for `radunexploreinfo[]`, and
    /// the walk goes on, or waits at the doors.
    #[allow(clippy::too_many_arguments)]
    fn lever_result(
        &mut self,
        run: &mut DunExploreRun,
        result: String,
        said: &str,
        f: &Facts<'_>,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        out.push(Do::Say(format!("DunNav-Explore: {said}.")));
        out.push(Do::Log(format!(
            "DunNav-Explore: lever result: {result} ({said})"
        )));
        if run.lever_result(&result) {
            self.rebuild(run, "after a lever", f, patrol, store, out);
        }
    }

    /// The lever errand, once a frame (`TickLeverErrand`): walk, use or stand on the plate,
    /// watch the door.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn tick_lever(
        &mut self,
        run: &mut DunExploreRun,
        here: Place,
        f: &Facts<'_>,
        x: &ExploreFacts,
        patrol: &mut DunPatrol,
        store: &dyn HazardStore,
        out: &mut Vec<Do>,
    ) {
        let now = f.now_ms;
        let (px, py, pz) = xyz(&here);
        let route_over = self.route.as_ref().is_none_or(|r| r.points.is_empty()) || x.finished;
        let doors = f.world.doors();
        let open = |id: u32| doors.iter().any(|d| d.id == id && d.open);
        let opened = run.opened_door(open);
        let Some(e) = run.errand.as_mut() else {
            return;
        };
        let (dist, dz) = (
            ((px - e.x).powi(2) + (py - e.y).powi(2)).sqrt(),
            (pz - e.z).abs(),
        );
        let (lever, door, name) = (e.lever, e.door, e.lever_name.clone());
        let unreachable = format!("unreachable {lever:08X} {door:08X}");
        let timed_out = format!(
            "couldn't get to {name} 0x{lever:08X} in {} s",
            LEVER_ERRAND_MAX_MS / 1000
        );
        if e.phase == LeverPhase::Walking {
            match lever_walk(e, now, dist, dz, f.running, route_over) {
                LeverWalk::TimedOut => {
                    self.lever_result(run, unreachable, &timed_out, f, patrol, store, out);
                }
                LeverWalk::Walking => {}
                LeverWalk::PlateTooFar(d) => {
                    out.push(Do::Route(false));
                    self.lever_result(
                        run,
                        unreachable,
                        &format!("couldn't step onto {name} 0x{lever:08X} ({d:.1} m off)"),
                        f,
                        patrol,
                        store,
                        out,
                    );
                }
                LeverWalk::LeverTooFar(d) => {
                    out.push(Do::Route(false));
                    self.lever_result(
                        run,
                        unreachable,
                        &format!("couldn't get to {name} 0x{lever:08X} ({d:.1} m off)"),
                        f,
                        patrol,
                        store,
                        out,
                    );
                }
                LeverWalk::OnPlate => out.push(Do::Route(false)),
                LeverWalk::Pull => {
                    out.push(Do::Route(false));
                    out.push(Do::Log(format!(
                        "DunNav-Explore: pull the lever for shut door 0x{door:08X}"
                    )));
                    out.push(Do::Use(lever));
                }
            }
            return;
        }
        // Waiting: the door named, or with none named any shut door, open?
        match lever_watch(e, now, opened.is_some()) {
            LeverWatch::TimedOut => {
                self.lever_result(run, unreachable, &timed_out, f, patrol, store, out);
            }
            LeverWatch::Opened => {
                let Some(d) = opened else {
                    return;
                };
                run.lever_opened(&d);
                self.refused.remove(&d.id);
                out.push(Do::Say(format!(
                    "DunNav-Explore: {name} 0x{lever:08X} opened {} 0x{:08X}. Going through it first ({} room(s) behind it).",
                    d.name, d.id, d.rooms_behind
                )));
                self.rebuild(run, "a lever opened a door", f, patrol, store, out);
            }
            LeverWatch::Watching { pull_again } => {
                if pull_again {
                    out.push(Do::Log(format!(
                        "DunNav-Explore: pull the lever for shut door 0x{door:08X} (again)"
                    )));
                    out.push(Do::Use(lever));
                }
            }
            LeverWatch::NotOpened { pull_again } => {
                if pull_again {
                    out.push(Do::Use(lever));
                }
                let what = if door != 0 {
                    format!("door 0x{door:08X}")
                } else {
                    "a shut door".to_owned()
                };
                self.lever_result(
                    run,
                    format!("notopened {lever:08X} {door:08X}"),
                    &format!("{name} 0x{lever:08X} didn't open {what}"),
                    f,
                    patrol,
                    store,
                    out,
                );
            }
        }
    }
}

/// What a build ask was for, at its answer.
#[derive(Debug)]
struct Built {
    rebuild: bool,
    why: String,
    scan: Option<Found>,
    stuck: bool,
    doors: Vec<DoorCandidate>,
    things: Vec<BlockerCandidate>,
    entered: i32,
    hazard_version: u32,
}

/// The things seen that may stand in a doorway the walk goes through (`ScanBlockersInto`
/// without the map): named like a web, or of a name it got stuck on this run, in its dungeon.
fn scan_blockers(run: &DunExploreRun, lb: u32, seen: &[SeenThing]) -> Vec<BlockerCandidate> {
    if lb == 0 {
        return Vec::new();
    }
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

/// The doors and things the travel placed, taken into the run (`ScanShutDoorsInto`,
/// `ScanBlockersInto`): whether any door was shut and any doorway closed.
fn place(
    run: &mut DunExploreRun,
    b: &Built,
    answer: &pyreal_navigation::dungeon::ExploreAnswer,
    out: &mut Vec<Do>,
) -> (bool, bool) {
    let (mut doors, mut things) = (false, false);
    if !answer.map_read {
        return (doors, things);
    }
    for (id, edges) in &answer.doors_placed {
        let Some(c) = b.doors.iter().find(|c| c.sighting.id == *id) else {
            continue;
        };
        let s = &c.sighting;
        if edges.is_empty() {
            run.doors_nowhere.insert(*id);
            out.push(Do::Log(format!(
                "DunNav-Explore: door 0x{id:08X} '{}' ({}) stands in no opening the map knows: left alone",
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
        doors = true;
        out.push(Do::Log(format!(
            "DunNav-Explore: shut door 0x{id:08X} '{}' ({}) at ({:.1},{:.1},{:.1}) cell {:08X}: {} opening(s) closed for the walk",
            s.name,
            c.why,
            s.x,
            s.y,
            s.z,
            s.cell,
            edges.len()
        )));
    }
    for (id, placed) in &answer.blockers_placed {
        let Some(t) = b.things.iter().find(|t| t.id == *id) else {
            continue;
        };
        match placed {
            None => {
                run.blockers_nowhere.insert(*id);
                out.push(Do::Log(format!(
                    "DunNav-Explore: 0x{id:08X} '{}' at ({:.1},{:.1},{:.1}) cell {:08X} stands in no doorway: left alone",
                    t.name, t.x, t.y, t.z, t.cell
                )));
            }
            Some(dw) => {
                run.blockers.insert(*id, t.name.clone());
                run.blocked_edges.extend(dw.edges.iter().copied());
                things = true;
                out.push(Do::Log(format!(
                    "DunNav-Explore: 0x{id:08X} '{}' ({}) at ({:.1},{:.1},{:.1}) cell {:08X} stands in the doorway between cells {:08X} and {:08X} ({} cell pair(s)): closed for the walk",
                    t.name,
                    t.class,
                    t.x,
                    t.y,
                    t.z,
                    t.cell,
                    dw.cell_a,
                    dw.cell_b,
                    dw.edges.len()
                )));
                out.push(Do::Say(format!(
                    "DunNav-Explore: {} in the doorway between cells {:08X} and {:08X}. Going round it; rooms only that way are left out.",
                    t.name, dw.cell_a, dw.cell_b
                )));
            }
        }
    }
    (doors, things)
}

// ── The explore in the client ───────────────────────────────────────────────────────────────

impl super::Native {
    /// The explore's facts beyond the patrol's: the route walk's end, the doors it gave up on and
    /// the monsters combat would fight.
    pub(super) fn explore_facts(&self) -> ExploreFacts {
        let here = self.world.obs.position;
        let monsters = self
            .world
            .obs
            .field
            .as_deref()
            .map(|field| {
                field
                    .monsters
                    .iter()
                    .filter_map(|m| {
                        let p = m.place?;
                        Some(Leftover {
                            id: m.id,
                            name: m.name.clone(),
                            cell: p.cell,
                            x: f64::from(p.x),
                            y: f64::from(p.y),
                            z: f64::from(p.z),
                            distance: here
                                .map_or(f64::from(m.distance), |h| f64::from(h.distance(&p))),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        ExploreFacts {
            finished: self.hunt.route_finished(),
            given_up_doors: self.hunt.doors_given_up(),
            monsters,
        }
    }

    /// `/ra dunnav-explore ...`: what can be done now is done and said, the rest at the next
    /// frame.
    pub(super) fn dun_explore_word(&mut self, words: &[String]) -> String {
        let starts = words
            .first()
            .is_none_or(|w| w.trim().eq_ignore_ascii_case("start"));
        if starts && !self.dun_explore.is_active() {
            self.follow_gives_way();
        }
        let dos = self.dun_explore.word(words);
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

    /// Hunting a route off and the explore's route taken off, while it is still the one walked
    /// (`ClearExploreRoute`).
    pub(super) fn clear_explore_route(&mut self, route: &Arc<Route>) {
        let ours = self.hunt.route().is_some_and(|r| Arc::ptr_eq(&r, route));
        if !ours {
            return;
        }
        self.hunt.set_route(None);
        if self
            .engine
            .is_on(pyreal_plugin_api::BotFeature::CombatRoute)
        {
            self.asks.push(super::Ask::Switch(
                pyreal_plugin_api::BotFeature::CombatRoute,
                false,
            ));
        }
    }
}

#[cfg(test)]
#[path = "dun_explore_tests.rs"]
mod tests;
