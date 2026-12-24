//! RynthAi's `/ra dunnav-to`, ported from `HandleDunNavToCommand` in `RynthAiCommands`, and its
//! walk-only trip (`RynthAiPlugin.WalkTrip`). It walks to an object or a cell in the dungeon the
//! character is in, on any floor, by the dungeon's map: the travel lays the walk from the
//! character's cell to the goal's own, and Hunting a route walks it once. With `walkonly` the
//! walk goes without fighting, looting, buffing or the meta. Those switches are remembered and put
//! back as they were when the trip ends: arrived, the run stopped, Hunting a route turned off,
//! another route taken, or the character out of the dungeon. A jump down a ledge (`jump`) is not
//! taken here.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::sync::Arc;

use pyreal_automation::{Place, Route, RouteKind, Waypoint};
use pyreal_navigation::dungeon::{NavToAnswer, PatrolAsk, PatrolOutcome, RouteAnswer, RouteAsk};
use pyreal_plugin_api::BotFeature;
use pyreal_primitives::ObjectId;

use super::dun_patrol::Facts;

/// What `/ra dunnav-to` alone says (`DunNavToUsage`).
pub const DUN_NAV_TO_USAGE: &str = "/ra dunnav-to <object id> [walkonly], or /ra dunnav-to cell <XXXXXXXX> [name] [walkonly], walks to an object or a cell in this dungeon, on any floor. With walkonly there is no fighting, looting, buffing or meta on the way, and they are put back after.";

/// What `/ra dunnav` alone says.
pub const DUN_NAV_USAGE: &str = "/ra dunnav <north> <east> walks to map coordinates in this dungeon, on the floor you stand on. South and west are written with a minus, as in /ra dunnav 12.5 -34.2.";

/// The word for a walk-only trip (`WalkOnlyWord`).
pub const WALK_ONLY: &str = "walkonly";

/// The route the walk is called, as the route list shows it.
pub const ROUTE_NAME: &str = "DunNav-To";

/// What `/ra dunnav-to` goes to.
#[derive(Debug, Clone, PartialEq)]
pub enum NavToGoal {
    /// An object, by id.
    Object(u32),
    /// A cell of this dungeon, and the name to call it by.
    Cell(u32, String),
    /// Map coordinates, north then east, on the character's own floor (`/ra dunnav`).
    Coords(f64, f64),
}

/// `/ra dunnav-to` read (`HandleDunNavToCommand`'s words, `TryParseDunNavCell`).
#[derive(Debug, Clone, PartialEq)]
pub struct NavToCmd {
    pub goal: NavToGoal,
    pub walk_only: bool,
    pub jump: bool,
}

/// The words after `/ra dunnav-to`.
///
/// # Errors
/// The usage line.
pub fn read_nav_to(args: &[String]) -> Result<NavToCmd, String> {
    let is = |w: &String, s: &str| w.trim().eq_ignore_ascii_case(s);
    let rest = args.get(1..).unwrap_or_default();
    let walk_only = rest.iter().any(|w| is(w, WALK_ONLY));
    let jump = rest.iter().any(|w| is(w, "jump"));
    let first = args.first().map(|a| a.trim()).unwrap_or_default();
    let goal = if first.eq_ignore_ascii_case("cell") {
        let c = args.get(1).map(|c| c.trim()).unwrap_or_default();
        let c = c
            .strip_prefix("0x")
            .or_else(|| c.strip_prefix("0X"))
            .unwrap_or(c);
        let cell = (c.len() == 8)
            .then(|| u32::from_str_radix(c, 16).ok())
            .flatten()
            .filter(|cell| cell & 0xFFFF >= 0x0100)
            .ok_or(DUN_NAV_TO_USAGE)?;
        let label = args
            .get(2..)
            .unwrap_or_default()
            .iter()
            .filter(|w| !is(w, "jump") && !is(w, WALK_ONLY))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned();
        NavToGoal::Cell(cell, label)
    } else {
        let id = match first
            .strip_prefix("0x")
            .or_else(|| first.strip_prefix("0X"))
        {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => first.parse::<u32>().ok(),
        };
        NavToGoal::Object(id.filter(|&i| i != 0).ok_or(DUN_NAV_TO_USAGE)?)
    };
    Ok(NavToCmd {
        goal,
        walk_only,
        jump,
    })
}

/// The words after `/ra dunnav` (`HandleDungeonNavCommand`): north and east.
///
/// # Errors
/// The usage line.
pub fn read_nav_coords(args: &[String]) -> Result<NavToCmd, String> {
    let n = |i: usize| {
        args.get(i)
            .and_then(|a| a.trim().trim_end_matches(',').parse::<f64>().ok())
            .filter(|x| x.is_finite())
            .ok_or(DUN_NAV_USAGE)
    };
    Ok(NavToCmd {
        goal: NavToGoal::Coords(n(0)?, n(1)?),
        walk_only: false,
        jump: false,
    })
}

/// The switches a walk-only trip took off, to put back (`WalkOnlyTrip`).
#[derive(Debug, Clone)]
pub struct WalkTrip {
    pub route: Arc<Route>,
    pub label: String,
    pub landblock: u16,
    pub combat: bool,
    pub looting: bool,
    pub buffing: bool,
    pub meta: bool,
    pub run_was_on: bool,
    /// The walk got under way: the run on and Hunting a route on, seen once.
    pub begun: bool,
}

impl WalkTrip {
    /// The features it took off.
    pub fn features(&self) -> impl Iterator<Item = BotFeature> {
        [
            (BotFeature::Combat, self.combat),
            (BotFeature::Loot, self.looting),
            (BotFeature::SelfBuff, self.buffing),
        ]
        .into_iter()
        .filter_map(|(f, on)| on.then_some(f))
    }
}

/// What a trip's frame sees (`WalkTripEndReason`'s reads).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TripFacts {
    /// The route walked now is the trip's.
    pub ours: bool,
    pub finished: bool,
    pub running: bool,
    pub route_on: bool,
    /// The character's landblock, when its place is known.
    pub landblock: Option<u16>,
}

/// Why the trip is over, `None` while it carries on (`WalkTripEndReason`). Before the walk got
/// under way the run and the route walk are still being switched on, and only another route or
/// another landblock ends it.
#[must_use]
pub fn trip_end(t: &WalkTrip, f: TripFacts) -> Option<&'static str> {
    if !f.ours {
        return Some("another route was loaded");
    }
    if t.begun && f.finished {
        return Some("arrived");
    }
    if t.begun && !f.running {
        return Some("the run was stopped");
    }
    if t.begun && !f.route_on {
        return Some("Hunting a route was turned off");
    }
    if f.landblock.is_some_and(|lb| lb != t.landblock) {
        return Some("you left the dungeon");
    }
    None
}

const fn on(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// The trip's start line (`BeginWalkTrip`).
#[must_use]
pub fn trip_start_line(t: &WalkTrip) -> String {
    format!(
        "Walk-only trip to {}. Combat {}, looting {}, buffing {}, meta {} and run {} are remembered and all off for the walk.",
        t.label,
        on(t.combat),
        on(t.looting),
        on(t.buffing),
        on(t.meta),
        on(t.run_was_on)
    )
}

/// The trip's end line (`EndWalkTrip`).
#[must_use]
pub fn trip_end_line(t: &WalkTrip, why: &str, stopped: bool) -> String {
    format!(
        "Walk-only trip to {} ended ({why}): combat {}, looting {}, buffing {}, meta {} as before{}",
        t.label,
        on(t.combat),
        on(t.looting),
        on(t.buffing),
        on(t.meta),
        if stopped { ", run stopped again." } else { "." }
    )
}

/// The walk asked for, and what its answer needs.
#[derive(Debug, Clone)]
struct Sent {
    id: u64,
    cmd: NavToCmd,
    what: String,
    name: String,
    goal_cell: u32,
    landblock: u16,
}

/// `/ra dunnav-to`'s state: the walk waiting, the one the travel lays, and the walk-only trip.
#[derive(Debug, Default)]
pub struct DunNavTo {
    wanted: Option<NavToCmd>,
    sent: Option<Sent>,
    trip: Option<WalkTrip>,
}

impl DunNavTo {
    /// The walk not laid yet is dropped with everything stopped.
    pub fn cancel_start(&mut self) {
        self.wanted = None;
        self.sent = None;
    }

    /// Whether the travel's answer `id` is this walk's.
    #[must_use]
    pub fn owns(&self, id: u64) -> bool {
        self.sent.as_ref().is_some_and(|s| s.id == id)
    }

    /// `kept` as it is without the trip, for the character's file (`ForgetWalkTrip`).
    pub fn as_before(&self, mut kept: super::kept::Kept) -> super::kept::Kept {
        if let Some(t) = &self.trip {
            kept.on.extend(t.features());
            if !t.run_was_on && !kept.paused {
                kept.set_paused(true);
            }
        }
        kept
    }

    /// Whether the meta was on before the trip.
    #[must_use]
    pub fn took_meta_off(&self) -> bool {
        self.trip.as_ref().is_some_and(|t| t.meta)
    }

    /// The trip ended by its settings being read again.
    pub const fn take_trip(&mut self) -> Option<WalkTrip> {
        self.trip.take()
    }

    /// Whether its walk-only trip is the route walked.
    #[must_use]
    pub const fn on_trip(&self) -> bool {
        self.trip.is_some()
    }
}

impl super::Native {
    /// `/ra dunnav-to`, or `/ra dunnav` with `coords`: the walk queued, or why not.
    ///
    /// # Errors
    /// What to tell the player instead.
    pub fn dun_nav_to_word(&mut self, coords: bool, args: &[String]) -> Result<String, String> {
        self.dun_nav_to.wanted = Some(if coords {
            read_nav_coords(args)?
        } else {
            read_nav_to(args)?
        });
        Ok(String::new())
    }

    /// The walk's frame: the trip's end looked for, then the walk asked of the travel.
    pub(super) fn dun_nav_to_step(
        &mut self,
        frame: &pyreal_client_runtime::frame_hook::HookFrame<'_>,
        f: &Facts<'_>,
        nav: &mut crate::nav::Nav,
    ) {
        self.walk_trip_step(f);
        let Some(cmd) = self.dun_nav_to.wanted.take() else {
            return;
        };
        let say = |n: &mut Self, line: String| {
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
            n.world.told.push(line);
        };
        // Off in a Thread on DreamWeave, as the patrol and the explore are. `/ra dunnav` isn't,
        // as in RynthAi.
        if self.dun_patrol.patrol_off && !matches!(cmd.goal, NavToGoal::Coords(..)) {
            say(self, super::threads::DUN_NAV_TO_OFF_MESSAGE.to_owned());
            return;
        }
        let Some(here) = f.here.filter(Place::indoors) else {
            say(self, "DunNav-To: you're not in a dungeon.".into());
            return;
        };
        let lb = u16::try_from(here.cell >> 16).unwrap_or(0);
        let (goal_cell, dest, name, what) = match &cmd.goal {
            NavToGoal::Cell(cell, label) => {
                if cell >> 16 != u32::from(lb) {
                    say(self, format!("DunNav-To: cell {cell:08X} isn't in this dungeon (you're in landblock {lb:04X})."));
                    return;
                }
                let name = if label.is_empty() {
                    format!("cell {cell:08X}")
                } else {
                    label.clone()
                };
                let what = format!("'{name}'");
                (*cell, (0.0, 0.0, 0.0), name, what)
            }
            // No cell is named: the map's nearest to them on this floor.
            NavToGoal::Coords(ns, ew) => {
                let Some(at) = crate::places::from_coords(*ns, *ew, f64::from(here.z)) else {
                    say(self, DUN_NAV_USAGE.to_owned());
                    return;
                };
                let (hx, hy, _) = here.global();
                let to = super::inventory::place_of(&at);
                let (x, y, _) = to.global();
                let name = pyreal_automation::away::where_words(Some(&to))
                    .trim_start_matches("around ")
                    .to_owned();
                (
                    0,
                    (
                        f64::from(here.x + x - hx),
                        f64::from(here.y + y - hy),
                        f64::from(here.z),
                    ),
                    name.clone(),
                    name,
                )
            }
            NavToGoal::Object(id) => {
                let oid = ObjectId(*id);
                let Some(at) = frame.places.object(oid).filter(|p| p.cell.0 != 0) else {
                    say(
                        self,
                        format!("DunNav-To: 0x{id:08X} has no position the client knows."),
                    );
                    return;
                };
                if at.cell.0 >> 16 != u32::from(lb) || at.cell.0 & 0xFFFF < 0x0100 {
                    say(
                        self,
                        format!(
                            "DunNav-To: 0x{id:08X} isn't in this dungeon (cell {:08X}).",
                            at.cell.0
                        ),
                    );
                    return;
                }
                let name = frame
                    .world
                    .weenie(oid)
                    .map(|w| w.pwd.name.clone())
                    .unwrap_or_default();
                let what = format!("'{name}' 0x{id:08X}");
                let o = at.frame.origin;
                (
                    at.cell.0,
                    (f64::from(o.x), f64::from(o.y), f64::from(o.z)),
                    name,
                    what,
                )
            }
        };
        let mut ask = PatrolAsk::new(
            here.cell,
            f64::from(here.x),
            f64::from(here.y),
            f64::from(here.z),
        );
        ask.live_hazards = self.dun_patrol.hazards.get_hazard_cells();
        ask.sheet_cells = self.dun_patrol.hazards.sheet_cells();
        ask.sheet_cells
            .extend(pyreal_navigation::dungeon::known_hazards::floor_cells(
                f.world.hazard_world(),
                self.dun_patrol.learned.rows(),
                u16::try_from(here.cell >> 16).unwrap_or(0),
            ));
        ask.route = Some(RouteAsk::NavTo {
            goal_cell,
            dest,
            by_cell: matches!(cmd.goal, NavToGoal::Cell(..)),
        });
        let id = nav.ask_patrol(ask);
        self.dun_nav_to.sent = Some(Sent {
            id,
            cmd,
            what,
            name,
            goal_cell,
            landblock: lb,
        });
    }

    /// The travel laid the walk `id`: walked, or why not.
    pub(super) fn dun_nav_to_answered(&mut self, id: u64, outcome: &PatrolOutcome) {
        let Some(sent) = self.dun_nav_to.sent.take().filter(|s| s.id == id) else {
            return;
        };
        let line = match outcome.route.as_deref() {
            Some(RouteAnswer::NavTo(a)) => self.nav_to_walk(&sent, a),
            _ => "DunNav-To: the dungeon map isn't loaded yet (try again in a moment).".to_owned(),
        };
        cat_log!(info, "automation", LogCat::Navigation, "{line}");
        self.world.told.push(line);
    }

    /// The walk laid, started: what to say.
    fn nav_to_walk(&mut self, s: &Sent, a: &NavToAnswer) -> String {
        let (route, cells, goal, path_cells) = match a {
            NavToAnswer::NotOnMap => {
                return format!(
                    "DunNav-To: cell {:08X} isn't on this dungeon's map.",
                    s.goal_cell
                )
            }
            NavToAnswer::Already => {
                return format!("DunNav-To: already in {:08X} ({}).", s.goal_cell, s.name)
            }
            NavToAnswer::NoWalk { start, goal } => {
                return format!(
                    "DunNav-To: no walk from {start:08X} to {} in {goal:08X} on the dungeon map (behind a ledge or a hazard?){}",
                    s.what,
                    if s.cmd.jump {
                        ", and jumping down a ledge isn't done here."
                    } else {
                        "."
                    }
                )
            }
            NavToAnswer::NoPoints => return format!("DunNav-To: no walk laid to {}.", s.what),
            NavToAnswer::Laid {
                route,
                cells,
                goal,
                path_cells,
                ..
            } => (route, cells, *goal, *path_cells),
        };
        #[allow(clippy::cast_possible_truncation)]
        let points = route
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let at = Place {
                    cell: cells.get(i).copied().filter(|&c| c != 0).unwrap_or(goal),
                    x: p.x as f32,
                    y: p.y as f32,
                    z: p.z as f32,
                };
                if p.doorway {
                    Waypoint::Doorway(at)
                } else {
                    Waypoint::Walk(at)
                }
            })
            .collect();
        let route = Arc::new(Route {
            name: ROUTE_NAME.to_owned(),
            kind: RouteKind::Once,
            points,
        });
        let n = route.points.len();
        let label = match &s.cmd.goal {
            NavToGoal::Cell(..) => format!("'{}'", s.name),
            NavToGoal::Object(_) | NavToGoal::Coords(..) => s.what.clone(),
        };
        if s.cmd.walk_only {
            self.begin_walk_trip(Arc::clone(&route), s.landblock, label);
        }
        self.install_walk(route, 0);
        // Hunting an area and Hunting a route are not on together.
        if self.engine.is_on(BotFeature::CombatRoam) {
            self.asks
                .push(super::Ask::Switch(BotFeature::CombatRoam, false));
        }
        if !self.engine.is_on(BotFeature::CombatRoute) {
            self.asks
                .push(super::Ask::Switch(BotFeature::CombatRoute, true));
        }
        if matches!(self.engine.phase(), pyreal_automation::Phase::Paused { .. }) {
            self.asks.push(super::Ask::Resume);
        }
        format!(
            "DunNav-To: {} in {goal:08X}: {path_cells} cells, {n} points, walking there{}",
            s.what,
            if s.cmd.walk_only {
                " (walk only: fighting, looting, buffing and the meta off until it ends, then put back)"
            } else {
                ""
            }
        )
    }

    /// The trip begun: the switches remembered, then fighting, looting, buffing and the meta off
    /// (`BeginWalkTrip`). A trip over a trip keeps the first one's switches.
    fn begin_walk_trip(&mut self, route: Arc<Route>, landblock: u16, label: String) {
        let running =
            self.engine.is_allowed() && self.engine.phase() == pyreal_automation::Phase::Running;
        let mut run_was_on = running;
        if let Some(old) = self.dun_nav_to.trip.take() {
            run_was_on = old.run_was_on;
            self.restore_trip_switches(&old);
        }
        let t = WalkTrip {
            route,
            label,
            landblock,
            combat: self.engine.is_on(BotFeature::Combat),
            looting: self.engine.is_on(BotFeature::Loot),
            buffing: self.engine.is_on(BotFeature::SelfBuff),
            meta: self.engine.meta().is_some(),
            run_was_on,
            begun: false,
        };
        for f in [BotFeature::Combat, BotFeature::Loot, BotFeature::SelfBuff] {
            self.asks.push(super::Ask::Switch(f, false));
        }
        if t.meta {
            if let Err(why) = self.meta_ask(super::metas::MetaAsk::Switch(false)) {
                cat_log!(
                    info,
                    "automation",
                    LogCat::Navigation,
                    "Walk-only trip: the meta could not be turned off: {why}"
                );
            }
        }
        cat_log!(
            info,
            "automation",
            LogCat::Navigation,
            "{}",
            trip_start_line(&t)
        );
        self.dun_nav_to.trip = Some(t);
    }

    /// The trip's end looked for, once a frame (`TickWalkTrip`).
    fn walk_trip_step(&mut self, f: &Facts<'_>) {
        let Some(t) = &self.dun_nav_to.trip else {
            return;
        };
        let facts = TripFacts {
            ours: f
                .hunt_route
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(r, &t.route)),
            finished: self.hunt.route_finished(),
            running: f.running,
            route_on: f.route_on,
            landblock: f.here.map(|h| u16::try_from(h.cell >> 16).unwrap_or(0)),
        };
        self.trip_step(facts);
    }

    fn trip_step(&mut self, facts: TripFacts) {
        let Some(t) = self.dun_nav_to.trip.as_mut() else {
            return;
        };
        if facts.running && facts.route_on {
            t.begun = true;
        }
        let Some(why) = trip_end(t, facts) else {
            return;
        };
        let t = self.dun_nav_to.trip.take().expect("a trip");
        // The whole run was stopped: the switches on would start it again.
        if !self.engine.is_allowed()
            || matches!(self.engine.phase(), pyreal_automation::Phase::Stopped(_))
        {
            if self.stopped_run.is_some() || self.engine.hard_stop().is_some() {
                self.kept.on.extend(t.features());
                self.metas.stopped_on |= t.meta;
            }
            let line = format!("Walk-only trip to {} ended (the run was stopped).", t.label);
            cat_log!(info, "automation", LogCat::Navigation, "{line}");
            self.world.told.push(line);
            return;
        }
        self.restore_trip_switches(&t);
        // Someone else's route now: the run is theirs, only the switches go back.
        let stopped = why != "another route was loaded" && !t.run_was_on && facts.running;
        if stopped {
            self.asks.push(super::Ask::Pause);
        }
        let line = trip_end_line(&t, why, stopped);
        cat_log!(info, "automation", LogCat::Navigation, "{line}");
        self.world.told.push(line);
    }

    /// The remembered switches put back (`RestoreWalkTripSwitches`).
    fn restore_trip_switches(&mut self, t: &WalkTrip) {
        for (f, on) in [
            (BotFeature::Combat, t.combat),
            (BotFeature::Loot, t.looting),
            (BotFeature::SelfBuff, t.buffing),
        ] {
            self.asks.push(super::Ask::Switch(f, on));
        }
        if t.meta && self.engine.meta().is_none() {
            if let Err(why) = self.meta_ask(super::metas::MetaAsk::Switch(true)) {
                cat_log!(
                    info,
                    "automation",
                    LogCat::Navigation,
                    "Walk-only trip: the meta could not be turned back on: {why}"
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "dun_nav_to_tests.rs"]
mod tests;
