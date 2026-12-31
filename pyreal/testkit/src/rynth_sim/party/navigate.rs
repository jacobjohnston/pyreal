//! Navigate as its button does it: the way asked of the client's planner, made into Horizon's
//! route, handed to RynthSuite as a route to the waypoint, and Hunting a route turned on. It is
//! watched to its end.

use std::path::Path;
use std::sync::Arc;

use pyreal_client_runtime::travel::{
    TravelAllow, TravelRequest, TravelStatus, TravelTarget, NATIVE_TRIP,
};
use pyreal_horizon::ui::panels::navigation::{MapSpot, NavPlanned};
use pyreal_horizon::ui::travel::{route_of, spot_of, Destination, TravelState};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::route_edit::{NavAsk, PlannedStep, Spot};
use pyreal_plugin_host::automation::Ask;
use pyreal_plugin_host::PluginHost;
use pyreal_primitives::{LandblockId, Position};
use pyreal_world_data::land_source::DatLandSource;
use serde_json::{json, Value};

/// How near the place, on the map, the walk ends to have arrived, metres.
const ARRIVED: f64 = 8.0;
/// Seconds between two lines of the trail.
const TRAIL_EACH: f64 = 1.0;
/// Seconds Hunting a route has to take the route up.
const TO_START: f64 = 10.0;
/// Seconds a plan may take, as Navigate waits.
const PLAN_WAIT: f64 = 30.0;

/// Where a journey stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// The planner was asked, then.
    Planning(f64),
    /// The route was handed over, then.
    Starting(f64),
    Walking,
    Over,
}

/// The land's heights, read from the data files.
pub struct Ground(DatLandSource);

impl Ground {
    /// # Errors
    /// Data files that do not read.
    pub fn open(dats: &Path) -> Result<Self, String> {
        let store = Arc::new(
            pyreal_dat::RetailDatStore::open_dir(dats)
                .or_else(|_| pyreal_dat::RetailDatStore::open_classic_dir(dats))
                .map_err(|e| e.to_string())?,
        );
        let region =
            pyreal_world_data::landblock::load_region(&store).map_err(|e| e.to_string())?;
        DatLandSource::new(store, &region)
            .map(Self)
            .map_err(|e| e.to_string())
    }

    fn at(&self, p: &Position) -> Option<f32> {
        let block = LandblockId(u16::try_from(p.cell.0 >> 16).ok()?);
        self.0
            .ground_height(block, p.frame.origin.x, p.frame.origin.y)
    }
}

impl std::fmt::Debug for Ground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ground")
    }
}

/// One journey by Navigate.
#[derive(Debug)]
pub struct Navigating {
    /// The plan, still to be asked of the travel.
    pub ask: Option<TravelRequest>,
    to: Destination,
    ground: Ground,
    pub travel: TravelState,
    stage: Stage,
    trail_at: f64,
    /// The plan as asked, asked again when a portal refuses the character, and how often it was.
    asked: TravelRequest,
    again: u32,
}

fn spot(s: MapSpot) -> Spot {
    let (east, north, up) = s.metres();
    Spot {
        east,
        north,
        up,
        cell: None,
    }
}

impl Navigating {
    /// Set out for `(ns, ew)`, the plan asked for as Navigate's is: on the land there, or at the
    /// height and in the cell given.
    ///
    /// # Errors
    /// A place off the map, or data files that do not read.
    pub fn new(
        (ns, ew, up): (f64, f64, Option<(f32, Option<u32>)>),
        dats: &Path,
        t: f64,
    ) -> Result<Self, String> {
        let to = Destination {
            name: "the place".into(),
            ns,
            ew,
        };
        let mut target = pyreal_horizon::ui::panels::map::position_at(ns, ew)
            .ok_or("the place is off the map")?;
        if let Some((z, cell)) = up {
            if let Some(cell) = cell {
                let (x, y) = pyreal_horizon::ui::panels::map::local_in(cell, ns, ew);
                target.cell = pyreal_primitives::CellId(cell);
                (target.frame.origin.x, target.frame.origin.y) = (x, y);
            }
            target.frame.origin.z = z;
        }
        let ask = TravelRequest::Plan {
            id: NATIVE_TRIP | 1,
            target: TravelTarget::Place(target),
            allow: TravelAllow {
                portals: true,
                spells: true,
                items: true,
                commands: true,
                drops: true,
                fall_share: 0.0,
                ends_when_stuck: false,
                cross_traps: true,
                remembers_creatures: true,
            },
        };
        Ok(Self {
            asked: ask.clone(),
            again: 0,
            ask: Some(ask),
            to,
            ground: Ground::open(dats)?,
            travel: TravelState::default(),
            stage: Stage::Planning(t),
            trail_at: t,
        })
    }

    #[must_use]
    pub fn over(&self) -> bool {
        self.stage == Stage::Over
    }

    /// What the travel told this frame.
    pub fn follow(&mut self, status: &TravelStatus) {
        self.travel.follow(status);
    }

    /// How far `at` is from the place on the map, metres.
    fn off(&self, at: &Position) -> f64 {
        let (ns, ew) = crate::nav_sweep::map_spot(at);
        pyreal_primitives::num::math::hypot(ns - self.to.ns, ew - self.to.ew) * 240.0
    }

    fn end(&mut self, how: &str, why: &str, at: &Position) -> Value {
        self.stage = Stage::Over;
        let o = at.frame.origin;
        json!({
            "kind": "navigated", "how": how, "text": why,
            "off": (self.off(at) * 10.0).round() / 10.0,
            "cell": format!("{:08X}", at.cell.0), "at": [o.x, o.y, o.z],
        })
    }

    /// One frame with the character at `at`: what to record.
    pub fn frame(
        &mut self,
        host: &mut PluginHost,
        at: &Position,
        died: bool,
        t: f64,
    ) -> Vec<Value> {
        let mut out = Vec::new();
        if self.stage == Stage::Over {
            return out;
        }
        if t >= self.trail_at {
            self.trail_at = t + TRAIL_EACH;
            let o = at.frame.origin;
            out.push(json!({
                "kind": "at", "cell": format!("{:08X}", at.cell.0), "at": [o.x, o.y, o.z],
            }));
        }
        if died {
            out.push(self.end("died", "", at));
            return out;
        }
        // Stopped to be planned again, as Navigate does it.
        let stopped = host
            .automation()
            .map(|n| n.nav_trip_again())
            .filter(|(n, _)| *n > self.again)
            .map(|(n, why)| (n, why.to_owned()));
        if let Some((n, why)) = stopped {
            if n > pyreal_horizon::ui::travel::MAX_REPLANS {
                out.push(self.end("stopped", &why, at));
                return out;
            }
            self.again = n;
            out.push(json!({ "kind": "planned_again", "text": why }));
            self.ask = Some(self.asked.clone());
            self.stage = Stage::Planning(t);
            return out;
        }
        match self.stage {
            Stage::Planning(since) => match self.travel.plan.take() {
                Some(Ok(legs)) => {
                    let ground = |p: &Position| self.ground.at(p);
                    let here = spot_of(at, &ground);
                    let Some(to) = self.travel.to.or_else(|| {
                        pyreal_horizon::ui::panels::map::position_at(self.to.ns, self.to.ew)
                    }) else {
                        return out;
                    };
                    let route = route_of(&legs, Some(here), spot_of(&to, &ground), &ground);
                    out.push(json!({
                        "kind": "route",
                        "steps": route.steps.iter().map(|(s, at, cell)| {
                            let (e, n, u) = at.metres();
                            json!({
                                "step": format!("{s:?}"),
                                "at": [e, n, u],
                                "cell": cell.map(|c| format!("{c:08X}")),
                            })
                        }).collect::<Vec<_>>(),
                        "notes": route.notes,
                    }));
                    host.nav_ask(NavAsk::NewRoute {
                        steps: route
                            .steps
                            .into_iter()
                            .map(|(step, at, cell)| {
                                let step = match step {
                                    NavPlanned::Point => PlannedStep::Point,
                                    NavPlanned::Portal { name, exit, sender } => {
                                        PlannedStep::Portal {
                                            name,
                                            exit: spot(exit),
                                            sender,
                                        }
                                    }
                                    NavPlanned::Recall { spell, lands } => PlannedStep::Recall {
                                        spell,
                                        lands: Some(spot(lands)),
                                    },
                                    NavPlanned::Item {
                                        name,
                                        recall,
                                        lands,
                                    } => PlannedStep::Item {
                                        name,
                                        recall,
                                        lands: spot(lands),
                                    },
                                    NavPlanned::Chat(t) => PlannedStep::Chat(t),
                                    NavPlanned::Pause(ms) => PlannedStep::Pause(ms),
                                };
                                (step, Spot { cell, ..spot(at) })
                            })
                            .collect(),
                        said: "To the place".into(),
                        to_waypoint: true,
                    });
                    host.ask_automation(Ask::Switch(BotFeature::CombatRoute, true));
                    self.stage = Stage::Starting(t);
                }
                Some(Err(why)) => out.push(self.end("no_route", &why, at)),
                None if t - since > PLAN_WAIT => out.push(self.end("no_plan", "timed out", at)),
                None => {}
            },
            Stage::Starting(since) => {
                if walks(host) {
                    self.stage = Stage::Walking;
                } else if self.off(at) <= ARRIVED {
                    out.push(self.end("arrived", "", at));
                } else if t - since > TO_START {
                    out.push(self.end("not_started", "", at));
                }
            }
            Stage::Walking => {
                if !walks(host) {
                    let how = if self.off(at) <= ARRIVED {
                        "arrived"
                    } else {
                        "stopped"
                    };
                    out.push(self.end(how, "", at));
                }
            }
            Stage::Over => {}
        }
        out
    }
}

fn walks(host: &mut PluginHost) -> bool {
    host.automation().is_some_and(|n| n.nav_walks_to_waypoint())
}
